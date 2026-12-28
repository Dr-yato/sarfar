#!/usr/bin/env python3
"""Check the hash chain of a SARFAR audit log: verify_audit_log.py LOG [KEY-FILE].

Prints the seal and exits 0 when every line follows from the one before.
Standard library only; docs/audit.md, "The hash chain", defines the bytes.
"""
import hashlib, hmac, json, sys

key = open(sys.argv[2], "rb").read() if len(sys.argv) > 2 else None
prev = b"0" * 64
for number, line in enumerate(open(sys.argv[1], "rb"), 1):
    # R without its "}", then ,"hash":" and 64 digits and "} and the \n.
    record, field, digits, end = line[:-76] + b"}", line[-76:-67], line[-67:-3], line[-3:]
    if key is None:
        digest = hashlib.sha256(prev + record).hexdigest().encode()
    else:
        digest = hmac.new(key, prev + record, "sha256").hexdigest().encode()
    if (field, digits, end) != (b',"hash":"', digest, b'"}\n') or json.loads(record)["seq"] != number:
        sys.exit(f"line {number} does not follow from the line before")
    prev = digest
if prev == b"0" * 64:
    sys.exit("the log is empty")
print(prev.decode())
