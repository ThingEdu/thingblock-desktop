#!/usr/bin/env python3
"""Write the device service's default key set into a staged package (build time only).

    write-default-env.py <keys-file-outside-the-repo> <output default.env>

Reads APP_KEY / APP_SECRET (or THINGEDGES_APP_ID / THINGEDGES_APP_SECRET) from the keys file and
writes THINGEDGES_APP_ID, THINGEDGES_APP_SECRET and THINGEDGES_PRODUCTION=true to the output (mode
0600). Prints ONE line to say what was used: the first 6 and last 4 characters of the app key,
nothing of the secret. Exit 1 with a message that holds no value when a half is missing.
"""
import os
import sys


def read(path):
    values = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, value = line.split("=", 1)
            values.setdefault(key.strip(), value.strip().strip("\"'"))
    return values


def pick(values, names):
    for name in names:
        if values.get(name):
            return values[name]
    return None


def mask(value):
    # Short values are not shown at all: 6 + 4 characters would be most of them.
    return f"{value[:6]}...{value[-4:]}" if len(value) >= 20 else "(short, not shown)"


def main(argv):
    if len(argv) != 3:
        print("usage: write-default-env.py <keys-file> <output>", file=sys.stderr)
        return 2
    source, target = argv[1], argv[2]
    try:
        values = read(source)
    except OSError:
        print("keys file cannot be read", file=sys.stderr)
        return 1
    app_id = pick(values, ["THINGEDGES_APP_ID", "APP_ID", "APP_KEY"])
    secret = pick(values, ["THINGEDGES_APP_SECRET", "APP_SECRET"])
    if not app_id or not secret:
        print("keys file needs APP_KEY and APP_SECRET (or THINGEDGES_APP_ID and THINGEDGES_APP_SECRET)", file=sys.stderr)
        return 1
    descriptor = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as out:
        out.write("# Written at build time from a file outside the repository. Not tracked in git.\n")
        out.write(f"THINGEDGES_APP_ID={app_id}\n")
        out.write(f"THINGEDGES_APP_SECRET={secret}\n")
        out.write("THINGEDGES_PRODUCTION=true\n")
    os.chmod(target, 0o600)
    print(f"keys embedded: app key {mask(app_id)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
