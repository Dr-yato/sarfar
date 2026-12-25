//! Running `require_approval` (v0.87), and in a test `expect_approved` and
//! `expect_denied`. [`crate::approvals`] holds what a request and an answer
//! are; this file makes the request from what the program computed, looks for
//! the answer, and goes on or stops. There is no way on but the last lines of
//! [`Vm::approval`], and in a test an answer the test gave.

use std::collections::VecDeque;
use std::rc::Rc;

use super::value::Value;
use super::{Rt, Vm};
use crate::approvals::{self, Answer, Exact, Found, Named, Pending, Request, Verdict};
use crate::audit::Event;
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::span::Span;
use crate::Interface;

/// The steps a question costs besides its text and values: the files it
/// reads and writes.
const QUESTION_STEPS: u64 = 1_000;

/// What one answer that a test gives takes until it is asked for: its text,
/// and its place in a list that may have twice the room it needs.
fn expected_size(text: &str) -> u64 {
    super::record::text_size(text.len() as u64).saturating_add(128)
}

/// What a run asked, and what a test answers.
#[derive(Default)]
pub(super) struct Asking {
    /// The questions so far, and those of them that this run used a yes for.
    number: u64,
    approved: u64,
    /// The question that stopped the run, for its report.
    pub(super) pending: Option<Box<Pending>>,
    /// Files written and transactions committed so far, which a run that is
    /// started again does again.
    pub(super) files: u64,
    pub(super) commits: u64,
    /// In a test: the answers it gives, in order, each for the question with
    /// this text, and where it says so.
    expected: VecDeque<(String, bool, Span)>,
    /// In a test: it stopped at a no that it expected.
    denied: bool,
}

impl Asking {
    /// What the answers take that a test gave and nothing asked for yet.
    pub(super) fn held(&self) -> u64 {
        self.expected
            .iter()
            .map(|(text, ..)| expected_size(text))
            .sum()
    }
}

impl Vm<'_> {
    /// `require_approval`: the text and, after it, each value as JSON are on
    /// the stack.
    pub(super) fn approval(&mut self, names: &Rc<Vec<String>>, span: Span) -> Rt<()> {
        let mut values = Vec::with_capacity(names.len());
        for name in names.iter().rev() {
            values.push(Named {
                name: name.clone(),
                value: Exact(self.pop_str(span)?),
            });
        }
        values.reverse();
        let text = self.pop_str(span)?;
        let bytes: usize = text.len()
            + values
                .iter()
                .map(|v| v.name.len() + v.value.0.len())
                .sum::<usize>();
        self.pre_charge(QUESTION_STEPS + bytes as u64 / 16)?;
        let characters = text.chars().count();
        if characters > approvals::MAX_TEXT || bytes > approvals::MAX_REQUEST {
            return Err(self.too_long(characters, bytes, span));
        }
        self.reserve(4 * bytes as u64, "require_approval", span)?;
        self.asking.number += 1;
        let at = self.user_span(span);
        if self.in_test {
            return self.answered_by_the_test(&text, at);
        }
        let Some(asked) = self.io.options().approvals.asked.as_deref() else {
            return Err(self.internal(span, "a request for an approval has no program"));
        };
        let place = crate::sources::file_index(at.start.line)
            .and_then(|index| asked.program.get(index))
            .map(|file| file.file.clone());
        let Some(file) = place else {
            return Err(self.internal(span, "a request for an approval has no place"));
        };
        let (_, function) = self.user_site(span);
        let request = Request::new(
            asked.program.clone(),
            asked.started.clone(),
            (
                file,
                crate::sources::local_line(at.start.line),
                at.start.column,
                function.into_owned(),
            ),
            self.asking.number,
            text,
            values,
        );
        let whole = request.to_text();
        if whole.is_empty() {
            return Err(self.internal(span, "a request for an approval cannot be written"));
        }
        if whole.len() > approvals::MAX_REQUEST {
            return Err(self.too_long(characters, whole.len(), span));
        }
        let digest = approvals::digest_of(&whole);
        let now = approvals::now();
        let store = self.io.options().approvals.store.as_ref();
        let mut found = store.map_or(Found::Nothing, |store| store.look(&digest, now));
        // The yes is used up before anything follows from it.
        let mut unmarked = None;
        if let (Found::Yes(answer), Some(store)) = (&found, store) {
            match store.take(answer, now) {
                Ok(true) => {
                    let answer = answer.clone();
                    self.asking.approved += 1;
                    self.note_approval(span, "approved", &digest, Some(&answer))?;
                    self.stack.push(Value::Bool(true));
                    return Ok(());
                }
                Ok(false) => found = Found::Used(answer.clone()),
                Err(why) => {
                    unmarked = Some(why);
                    found = Found::Invalid(
                        "that it is used now could not be written into the directory of approvals",
                    )
                }
            }
        }
        let (action, answer) = match &found {
            Found::Yes(_) | Found::Nothing => ("requested", None),
            Found::No(answer) => ("denied", Some(answer.clone())),
            Found::Expired(answer) => ("expired", Some(answer.clone())),
            Found::Used(answer) => ("used", Some(answer.clone())),
            Found::Invalid(_) => ("invalid", None),
        };
        let kept = match (&found, store) {
            (Found::No(_), _) | (_, None) => None,
            // Another yes would end in the same way.
            (_, Some(store)) => Some(match unmarked {
                Some(why) => Err(why),
                None => store.keep(&digest, &whole),
            }),
        };
        self.note_approval(span, action, &digest, answer.as_ref())?;
        let stop = self.not_approved(&request, &digest, &found, kept, at);
        self.asking.pending = Some(Box::new(Pending {
            digest,
            request: Some(whole),
        }));
        Err(stop)
    }

    fn note_approval(
        &mut self,
        span: Span,
        action: &'static str,
        request: &str,
        answer: Option<&Answer>,
    ) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        self.record_event(
            span,
            Event::Approval {
                action,
                request: request.to_string(),
                by: answer.map(|answer| answer.by.clone()),
                until: answer.map(|answer| answer.until.clone()),
            },
        )
    }

    fn too_long(&self, characters: usize, bytes: usize, span: Span) -> Box<Diagnostic> {
        self.diag(
            ErrorId::ApprovalCall,
            self.user_span(span),
            format!("a person cannot decide on this: the text has {characters} characters and the request {bytes} bytes, and the most are {} and {}", approvals::MAX_TEXT, approvals::MAX_REQUEST),
            Some("Ask about what matters for the decision: a total, how many there are, and the few that stand out, not every row. A text from outside is cut before it is shown.".into()),
        )
    }

    /// The stop at a step that nobody approved, or that a person refused.
    fn not_approved(
        &self,
        request: &Request,
        digest: &str,
        found: &Found,
        kept: Option<Result<std::path::PathBuf, String>>,
        at: Span,
    ) -> Box<Diagnostic> {
        let text = approvals::visible(&request.text);
        let by = |answer: &Answer| {
            let who = approvals::visible(&answer.by);
            match &answer.reason {
                Some(reason) => format!("{who} at {}: {}", answer.at, approvals::visible(reason)),
                None => format!("{who} at {}", answer.at),
            }
        };
        if let Found::No(answer) = found {
            return self.diag(
                ErrorId::ApprovalDenied,
                at,
                format!("a person said no to this step: {text}, denied by {}", by(answer)),
                Some("Do not ask the same again: change what the reason names. A changed text, value, program, or argument is a new question. The no holds until its time is over, or until the person answers otherwise.".into()),
            );
        }
        let why = match found {
            Found::Expired(answer) => {
                let what = match answer.answer {
                    Verdict::Approved => "yes",
                    Verdict::Denied => "no",
                };
                format!("the {what} of {} held until {}", by(answer), answer.until)
            }
            Found::Used(answer) => format!(
                "the yes of {} was good for one time, and a run has used it",
                by(answer)
            ),
            Found::Invalid(why) => format!("there is an answer that counts for nothing: {why}"),
            _ => "nobody has approved it yet".to_string(),
        };
        let mut before = Vec::new();
        for (count, one, many) in [
            (self.asking.files, "file was written", "files were written"),
            (
                self.asking.commits,
                "transaction was committed",
                "transactions were committed",
            ),
            (
                self.asking.approved,
                "approval was used up",
                "approvals were used up",
            ),
        ] {
            match count {
                0 => {}
                1 => before.push(format!("1 {one}")),
                n => before.push(format!("{n} {many}")),
            }
        }
        let before = if before.is_empty() {
            String::new()
        } else {
            format!(
                "; before it, {}, all of which a new run does, and asks, again",
                before.join(" and ")
            )
        };
        let options = self.io.options();
        let fix = match (kept, options.interface) {
            // A server tells its clients no path of its machine.
            (Some(Ok(_)), interface)
                if interface == Interface::Mcp || options.call_name.is_some() =>
            {
                format!("A person who holds the key decides, with `sarfar approve {} --key-file KEY` in the directory of approvals of this server. Then make the same call again, with the same arguments: whoever calls cannot approve.", approvals::request_name(digest))
            }
            (Some(Ok(file)), _) => format!("A person who holds the key reads the question and answers it with `sarfar approve {} --key-file KEY`. Then start the program again in the same way: the yes is for this text, these values, this program, and these arguments, and for one time.", file.display()),
            (Some(Err(why)), _) => format!("The directory of approvals takes no file: {why}. Make room there, or let this process write there, and start again."),
            (None, Interface::Mcp) => "This server was started without approvals, so no call goes past this step. A person who wants them starts it with `sarfar mcp --approvals DIR --approval-key-file KEY` (docs/approvals.md). `approval.request` in the result is the question.".to_string(),
            (None, _) => "Start it with `--approvals DIR --approval-key-file KEY`: the question goes into DIR, and a person who holds the key answers it with `sarfar approve` (docs/approvals.md).".to_string(),
        };
        self.diag(
            ErrorId::ApprovalNeeded,
            at,
            format!("stopped for the approval of a person: {text}: {why}{before}"),
            Some(fix),
        )
    }

    /// `expect_approved(text)` and `expect_denied(text)` of a test.
    pub(super) fn expect_approval(&mut self, text: String, yes: bool, span: Span) -> Rt<()> {
        if !self.in_test {
            return Err(self.internal(span, "a test's answer outside a test"));
        }
        self.budget.add(expected_size(&text));
        self.asking.expected.push_back((text, yes, span));
        self.stack.push(Value::Bool(true));
        Ok(())
    }

    fn answered_by_the_test(&mut self, text: &str, at: Span) -> Rt<()> {
        let shown = approvals::visible(text);
        match self.asking.expected.pop_front() {
            Some((expected, yes, _)) if expected == text => {
                if yes {
                    self.stack.push(Value::Bool(true));
                    return Ok(());
                }
                self.asking.denied = true;
                Err(self.diag(
                    ErrorId::ApprovalDenied,
                    at,
                    format!("the test denies {shown}"),
                    None,
                ))
            }
            Some((expected, ..)) => Err(self.diag(
                ErrorId::ApprovalNeeded,
                at,
                format!("the test answers another question: the code asks {shown}, and the test expects {}", approvals::visible(&expected)),
                Some("Correct the text in the test, or the code that asks. A test answers the questions in the order in which they are asked.".into()),
            )),
            None => Err(self.diag(
                ErrorId::ApprovalNeeded,
                at,
                format!("this step needs the approval of a person, and the test does not say what the answer is: {shown}"),
                Some(format!("In the test, before the call: `expect_approved({text})` for a yes, or `expect_denied({text})` for a no, with which the test ends here and has passed.", text = crate::capabilities::json_string(text))),
            )),
        }
    }

    /// The end of a test: a no that it expected is its end, and each answer
    /// it gave was asked for.
    pub(super) fn asked_as_expected(&mut self, result: Rt<()>) -> Rt<()> {
        let result = match result {
            Err(_) if self.asking.denied => Ok(()),
            other => other,
        };
        result?;
        match self.asking.expected.pop_front() {
            None => Ok(()),
            Some((text, _, span)) => Err(self.diag(
                ErrorId::AssertFailed,
                span,
                format!("the test expects the question {}, and nothing asked it", approvals::visible(&text)),
                Some("The code went another way, or asked fewer questions. Fix the code under test, or the expectation if that is what is wrong.".into()),
            )),
        }
    }
}
