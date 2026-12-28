#!/usr/bin/env python3
"""Sign a CI build of the iPhone app here and send it to TestFlight.

    ios/testflight.py RUN_ID [--upload]

Without --upload it stops at the signed build/Tether.ipa. Needs gh, openssl
and rcodesign, and the Apple keys in ~/.config/tether-release, which never go
to GitHub.
"""
import base64, hashlib, json, pathlib, plistlib, shutil, subprocess, sys, tarfile, tempfile, time
import urllib.error, urllib.request, zipfile

APP_ID = "6843773341"
API = "https://api.appstoreconnect.apple.com"
keys = pathlib.Path.home() / ".config/tether-release"
env = dict(line.split("=", 1) for line in (keys / "apple.env").read_text().split())
build = pathlib.Path(__file__).resolve().parent / "build"


def run(*command, **options):
    return subprocess.run([str(part) for part in command], check=True, **options)


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def token():
    now = int(time.time())
    header = {"alg": "ES256", "kid": env["ASC_KEY_ID"], "typ": "JWT"}
    claims = {"iss": env["ISSUER_ID"], "iat": now, "exp": now + 600, "aud": "appstoreconnect-v1"}
    text = ".".join(b64(json.dumps(part).encode()) for part in (header, claims))
    key = keys / f"AuthKey_{env['ASC_KEY_ID']}.p8"
    der = run("openssl", "dgst", "-sha256", "-sign", key, input=text.encode(), capture_output=True).stdout
    # DER holds the two numbers; a JWT wants them bare.
    size = der[3]
    numbers = der[4:4 + size], der[6 + size:]
    return text + "." + b64(b"".join(int.from_bytes(n, "big").to_bytes(32, "big") for n in numbers))


def api(method, path, kind=None, attributes=None, id=None, **related):
    data = {"type": kind, "attributes": attributes or {}}
    if id:
        data["id"] = id
    if related:
        data["relationships"] = {name: {"data": {"type": t, "id": i}} for name, (t, i) in related.items()}
    request = urllib.request.Request(
        API + path, method=method, data=json.dumps({"data": data}).encode() if kind else None,
        headers={"Authorization": "Bearer " + token(), "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return json.load(response)["data"]
    except urllib.error.HTTPError as error:
        errors = json.load(error).get("errors", [])
        sys.exit(f"{method} {path}: {error.code} " + "; ".join(e.get("detail") or e["title"] for e in errors))


def put(file, content):
    """Send a file's content the way Apple asked for when it was announced."""
    for part in file["attributes"]["uploadOperations"]:
        headers = {header["name"]: header["value"] for header in part["requestHeaders"]}
        chunk = content[part["offset"]:part["offset"] + part["length"]]
        with urllib.request.urlopen(urllib.request.Request(
            part["url"], method=part["method"], data=chunk, headers=headers,
        ), timeout=600):
            pass


def sign(run_id, work):
    """The CI build, signed, as an .ipa."""
    run("gh", "run", "download", run_id, "-n", "ios-unsigned", "-D", work)
    payload = work / "Payload"
    with tarfile.open(work / "Tether-unsigned.tgz") as archive:
        archive.extractall(payload, filter="data")
    app = payload / "Tether.app"
    # Each bundle gets its own profile, and the entitlements it allows.
    bundles = {".": "tether.mobileprovision", "PlugIns/NotificationService.appex": "notifications.mobileprovision"}
    scoped = []
    for path, name in bundles.items():
        if not (app / path).exists():
            sys.exit(f"{path} is missing from the build")
        profile = keys / name
        shutil.copyfile(profile, app / path / "embedded.mobileprovision")
        decoded = run("openssl", "smime", "-inform", "der", "-verify", "-noverify", "-in", profile, capture_output=True)
        allowed = plistlib.loads(decoded.stdout)["Entitlements"]
        allowed["keychain-access-groups"] = [allowed["application-identifier"]]
        entitlements = work / (pathlib.Path(name).stem + ".entitlements.plist")
        entitlements.write_bytes(plistlib.dumps(allowed))
        scoped += ["--entitlements-xml-file", str(entitlements) if path == "." else f"{path}:{entitlements}"]
    run(
        shutil.which("rcodesign") or pathlib.Path.home() / ".cargo/bin/rcodesign", "sign", "--pem-file", keys / "apple-distribution.key",
        "--certificate-der-file", keys / "apple-distribution.cer", *scoped, app,
    )
    ipa = build / "Tether.ipa"
    build.mkdir(exist_ok=True)
    with zipfile.ZipFile(ipa, "w", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted(payload.rglob("*")):
            if path.is_symlink():
                sys.exit(f"{path} is a link, which an iPhone app can't hold")
            archive.write(path, path.relative_to(work))
    return ipa, plistlib.loads((app / "Info.plist").read_bytes())


def upload(ipa, info):
    content = ipa.read_bytes()
    made = api("POST", "/v1/buildUploads", "buildUploads", {
        "cfBundleShortVersionString": info["CFBundleShortVersionString"],
        "cfBundleVersion": info["CFBundleVersion"], "platform": "IOS",
    }, app=("apps", APP_ID))
    file = api("POST", "/v1/buildUploadFiles", "buildUploadFiles", {
        "assetType": "ASSET", "fileName": ipa.name, "fileSize": len(content), "uti": "com.apple.ipa",
    }, buildUpload=("buildUploads", made["id"]))
    put(file, content)
    api("PATCH", f"/v1/buildUploadFiles/{file['id']}", "buildUploadFiles", {"uploaded": True}, id=file["id"])
    print("uploaded; Apple is checking it", flush=True)
    while True:
        time.sleep(20)
        state = api("GET", f"/v1/buildUploads/{made['id']}")["attributes"]["state"]
        if state["state"] not in ("AWAITING_UPLOAD", "PROCESSING"):
            break
    print(json.dumps(state, indent=1))
    if state["state"] != "COMPLETE":
        sys.exit(1)


with tempfile.TemporaryDirectory() as folder:
    ipa, info = sign(sys.argv[1], pathlib.Path(folder))
print(ipa, info["CFBundleShortVersionString"], info["CFBundleVersion"], hashlib.sha256(ipa.read_bytes()).hexdigest())
if "--upload" in sys.argv[2:]:
    upload(ipa, info)
