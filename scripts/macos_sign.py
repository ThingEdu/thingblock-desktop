#!/usr/bin/env python3
"""Sign every Mach-O of a ThingEdu.app, inside out, for Developer ID distribution.

Usage: macos_sign.py <app> <identity>      ("-" = ad-hoc dry run, never distributable)

Changes the app in place (the caller passes a copy). Also covers what `codesign --deep` misses:
binaries under Resources and inside jars. Regenerates the device-service manifest, which the app
checks at start-up and which signing would otherwise invalidate.
"""
import hashlib
import os
import subprocess
import sys
import tempfile
import zipfile

ENTITLEMENTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "entitlements-macos")
MAGICS = {bytes.fromhex(h) for h in ("cffaedfe", "cefaedfe", "feedfacf", "feedface", "cafebabe")}
MIN_NOTARY_SDK = (10, 9)

# Path inside the app -> entitlements file. Everything else gets none.
RULES = {
    "Contents/MacOS/thingblock-link": "bluetooth-helper",
    "Contents/Resources/device-service/runtime/bin/java": "java",
    "Contents/Resources/device-service/runtime/bin/keytool": "java",
}
JAR_RULES = {"thingedges-ble-sidecar/macos-arm64/thingedges-ble-sidecar": "bluetooth-helper"}


def is_macho(head):
    if head[:4] not in MAGICS:
        return False
    # 0xcafebabe also starts a Java class file; a universal binary has few architectures.
    return head[:4] != bytes.fromhex("cafebabe") or int.from_bytes(head[4:8], "big") <= 20


def run(*cmd):
    done = subprocess.run(cmd, capture_output=True, text=True, errors="replace")
    if done.returncode:
        sys.exit("macos_sign: %s failed: %s" % (" ".join(cmd), done.stderr.strip()))
    return done.stdout


def codesign(path, identity, entitlements=None):
    cmd = ["codesign", "--force", "--sign", identity, "--options", "runtime"]
    cmd.append("--timestamp=none" if identity == "-" else "--timestamp")
    plist = os.path.join(ENTITLEMENTS, entitlements + ".plist") if entitlements else None
    if identity == "-":
        # Ad-hoc code has no team, so library validation would refuse the app's own libraries
        # (the Java runtime, the avr-gcc linker plugin). A real Developer ID does not need this.
        with open(plist or os.devnull) as f:
            text = f.read() or '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0">\n<dict>\n</dict>\n</plist>\n'
        with tempfile.NamedTemporaryFile("w", suffix=".plist", delete=False) as tmp:
            tmp.write(text.replace(
                "</dict>", "\t<key>com.apple.security.cs.disable-library-validation</key>\n\t<true/>\n</dict>"))
        plist = tmp.name
    if plist:
        cmd += ["--entitlements", plist]
    run(*cmd, path)
    if identity == "-":
        os.unlink(plist)


def raise_old_sdk(path):
    """The notary service refuses binaries linked against an SDK older than 10.9."""
    lines = run("vtool", "-show-build", path).split("\n")
    fields = dict(l.split()[:2] for l in lines if len(l.split()) == 2)
    if fields.get("cmd") != "LC_VERSION_MIN_MACOSX" or "sdk" not in fields:
        return
    if tuple(int(x) for x in fields["sdk"].split(".")[:2]) < MIN_NOTARY_SDK:
        run("vtool", "-set-version-min", "macos", fields["version"], "10.9", "-replace",
            "-output", path, path)
        print("  raised SDK %s -> 10.9: %s" % (fields["sdk"], os.path.basename(path)))


def rewrite_jar(path, identity):
    """Sign the Mach-O entries of a jar; drop macOS natives that cannot load on arm64."""
    with zipfile.ZipFile(path) as jar:
        infos = jar.infolist()
        changes = {}
        with tempfile.TemporaryDirectory() as tmp:
            for info in infos:
                if info.is_dir():
                    continue
                with jar.open(info) as f:
                    head = f.read(8)
                if not is_macho(head):
                    continue
                one = os.path.join(tmp, os.path.basename(info.filename))
                with open(one, "wb") as out:
                    out.write(jar.read(info))
                archs = subprocess.run(["lipo", "-archs", one], capture_output=True, text=True).stdout
                if "arm64" not in archs.split():
                    changes[info.filename] = None
                    print("  dropped (no arm64 slice): %s ! %s" % (os.path.basename(path), info.filename))
                    continue
                os.chmod(one, 0o755)
                raise_old_sdk(one)
                codesign(one, identity, JAR_RULES.get(info.filename))
                with open(one, "rb") as f:
                    changes[info.filename] = f.read()
                print("  signed in jar: %s ! %s" % (os.path.basename(path), info.filename))
        if not changes:
            return
        if any(i.filename.startswith("META-INF/") and i.filename.endswith(".SF") for i in infos):
            sys.exit("macos_sign: %s is a signed jar; changing it would break its signature" % path)
        with zipfile.ZipFile(path + ".new", "w") as out:
            for info in infos:
                data = changes.get(info.filename, b"")
                if data is None:
                    continue
                out.writestr(info, data or jar.read(info), compress_type=info.compress_type)
    os.replace(path + ".new", path)


def write_manifest(folder):
    manifest = os.path.join(folder, "MANIFEST.sha256")
    with open(manifest) as f:
        header = [line for line in f if line.startswith("#")]
    names = []
    for top, _, files in os.walk(folder):
        for name in files:
            path = os.path.join(top, name)
            if path != manifest and not os.path.islink(path):
                names.append(os.path.relpath(path, folder))
    with open(manifest, "w") as out:
        out.writelines(header)
        for name in sorted(names, key=os.fsencode):
            with open(os.path.join(folder, name), "rb") as f:
                out.write("%s  %s\n" % (hashlib.sha256(f.read()).hexdigest(), name))


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    app, identity = os.path.realpath(sys.argv[1]), sys.argv[2]
    main_binary = os.path.join(app, "Contents/MacOS/ThingEdu")
    machos, jars = [], []
    for top, _, files in os.walk(app):
        for name in files:
            path = os.path.join(top, name)
            if os.path.islink(path) or path == main_binary:
                continue
            with open(path, "rb") as f:
                head = f.read(8)
            if is_macho(head):
                machos.append(path)
            elif head[:4] == b"PK\x03\x04":
                jars.append(path)
    for path in sorted(jars):
        rewrite_jar(path, identity)
    # Deepest first: libraries before the programs that sit above them.
    for path in sorted(machos, key=lambda p: (-p.count(os.sep), p)):
        mode = os.stat(path).st_mode
        os.chmod(path, mode | 0o200)
        raise_old_sdk(path)
        codesign(path, identity, RULES.get(os.path.relpath(path, app)))
        os.chmod(path, mode)
    print("  signed %d Mach-O files outside jars" % len(machos))
    write_manifest(os.path.join(app, "Contents/Resources/device-service"))
    codesign(app, identity, "app")
    run("codesign", "--verify", "--deep", "--strict", app)
    print("  signed and verified: %s" % os.path.basename(app))


if __name__ == "__main__":
    main()
