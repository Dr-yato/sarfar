"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line per request with its approvals joined by commas, or ERROR."""


def sfr_body(inp, dec):
    reqs = ", ".join(f'Request(requester: "{who}", vendor_id: {v}, date: "{d}", amount: money({dec(a)}, "{c}"))'
                     for who, v, d, c, a in inp["requests"])
    rates = ", ".join(f'"{k}": {dec(x)}' for k, x in inp["rates"].items())
    return (f"    requests: [Request] := [{reqs}]\n"
            f"    rates: Map[string, decimal] := {{{rates}}}\n"
            "    match approvals(requests, rates) {\n"
            "        Ok(value) {\n            for roles in &value {\n"
            '                echo(join(clone(roles), ","))\n            }\n        }\n'
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    reqs = ", ".join(f'S.Request("{who}", {v}, "{d}", Decimal("{a}"), "{c}")' for who, v, d, c, a in inp["requests"])
    rates = ", ".join(f'"{k}": Decimal("{x}")' for k, x in inp["rates"].items())
    return f'r = [",".join(x) for x in S.approvals([{reqs}], {{{rates}}})]'
