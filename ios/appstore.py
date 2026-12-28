#!/usr/bin/env python3
"""Send a version that's already on TestFlight to App Store review.

    ios/appstore.py VERSION NOTES.md [PICTURES]

NOTES.md becomes "What's New": one change per "- " line, Markdown marks
dropped. PICTURES has new screenshots, in the order of their names, in its
folders iPhone and iPad; without it the old ones stay. The version goes on
sale by itself once Apple approves it. If an older version is still waiting
for review, it's taken back and replaced; if one is already being reviewed,
this stops and the next release tries again.
"""
import json, pathlib, re, sys, time, urllib.error, urllib.request

here = pathlib.Path(__file__).resolve().parent
source = (here / "testflight.py").read_text().split("def sign(")[0]
exec(compile(source, str(here / "testflight.py"), "exec"))

EDITABLE = {"PREPARE_FOR_SUBMISSION", "DEVELOPER_REJECTED", "REJECTED", "METADATA_REJECTED", "INVALID_BINARY"}
WAITING = {"WAITING_FOR_REVIEW", "READY_FOR_REVIEW"}
# Apple shrinks these for smaller devices.
SCREENS = {"iPhone": "APP_IPHONE_67", "iPad": "APP_IPAD_PRO_3GEN_129"}


def call(method, path, body=None):
    request = urllib.request.Request(
        API + path, method=method, data=json.dumps(body).encode() if body else None,
        headers={"Authorization": "Bearer " + token(), "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            text = response.read()
            return json.loads(text) if text else {}
    except urllib.error.HTTPError as error:
        errors = json.load(error).get("errors", [])
        sys.exit(f"{method} {path}: {error.code} " + "; ".join(e.get("detail") or e["title"] for e in errors))


def whats_new(markdown):
    lines = []
    for line in markdown.splitlines():
        line = re.sub(r"\*\*|`", "", line).strip()
        if line.startswith("- "):
            lines.append("• " + line[2:])
        elif line and lines:
            lines[-1] += " " + line
    return "\n".join(lines)[:4000]


def versions():
    return call("GET", f"/v1/apps/{APP_ID}/appStoreVersions?filter[platform]=IOS&limit=20")["data"]


def take_back_waiting():
    """Cancel a review that hasn't started, so its version can be edited."""
    submissions = call("GET", f"/v1/reviewSubmissions?filter[app]={APP_ID}&filter[platform]=IOS"
                              "&filter[state]=WAITING_FOR_REVIEW,READY_FOR_REVIEW")["data"]
    for submission in submissions:
        print("taking back the review that's waiting")
        call("PATCH", f"/v1/reviewSubmissions/{submission['id']}",
             {"data": {"type": "reviewSubmissions", "id": submission["id"], "attributes": {"canceled": True}}})
    for _ in range(30):
        if not any(v["attributes"]["appStoreState"] in WAITING for v in versions()):
            return
        time.sleep(10)
    sys.exit("Apple didn't let go of the waiting version; try again later")


def put_pictures(localization, folder):
    """The version's screenshots, in place of those it has from the one before
    (both together may be ten)."""
    path = f"/v1/appStoreVersionLocalizations/{localization}/appScreenshotSets?limit=50"
    sets = {s["attributes"]["screenshotDisplayType"]: s["id"] for s in call("GET", path)["data"]}
    for kind, screen in SCREENS.items():
        pictures = sorted((folder / kind).glob("*.png"))
        old = call("GET", f"/v1/appScreenshotSets/{sets[screen]}/appScreenshots?limit=50")["data"]
        new = []
        for picture in pictures:
            content = picture.read_bytes()
            made = api("POST", "/v1/appScreenshots", "appScreenshots",
                       {"fileName": f"{kind}-{picture.name}", "fileSize": len(content)},
                       appScreenshotSet=("appScreenshotSets", sets[screen]))
            put(made, content)
            api("PATCH", f"/v1/appScreenshots/{made['id']}", "appScreenshots",
                {"uploaded": True, "sourceFileChecksum": hashlib.md5(content).hexdigest()}, id=made["id"])
            new.append(made["id"])
        for one in new:
            for _ in range(60):
                state = api("GET", f"/v1/appScreenshots/{one}")["attributes"]["assetDeliveryState"]
                if state["state"] in ("COMPLETE", "FAILED"):
                    break
                time.sleep(5)
            if state["state"] != "COMPLETE":
                sys.exit(f"Apple didn't take a picture for the {kind}: {state}")
        for one in old:
            call("DELETE", f"/v1/appScreenshots/{one['id']}")
        print(f"{len(new)} pictures for the {kind}")


def main(version, notes, pictures=None):
    text = whats_new(pathlib.Path(notes).read_text())
    pictures = pictures and pathlib.Path(pictures)
    if pictures and not all(any((pictures / kind).glob("*.png")) for kind in SCREENS):
        sys.exit(f"{pictures} has no pictures for one of {', '.join(SCREENS)}")
    # A build that was just uploaded takes Apple a while to process.
    for _ in range(60):
        builds = call("GET", f"/v1/builds?filter[app]={APP_ID}&filter[preReleaseVersion.version]={version}"
                             "&filter[processingState]=VALID&sort=-uploadedDate&limit=1")["data"]
        if builds:
            break
        time.sleep(60)
    else:
        sys.exit(f"no processed TestFlight build of {version} after an hour")
    build = builds[0]["id"]

    states = {v["attributes"]["versionString"]: v for v in versions()}
    current = states.get(version)
    if current and current["attributes"]["appStoreState"] not in EDITABLE | WAITING:
        sys.exit(f"{version} is already {current['attributes']['appStoreState']}")
    if any(v["attributes"]["appStoreState"] == "IN_REVIEW" for v in states.values()):
        sys.exit("Apple is reviewing another version right now; the next release will go")
    if any(v["attributes"]["appStoreState"] in WAITING for v in states.values()):
        take_back_waiting()

    editable = [v for v in versions() if v["attributes"]["appStoreState"] in EDITABLE]
    if editable:
        target = editable[0]["id"]
        call("PATCH", f"/v1/appStoreVersions/{target}", {"data": {
            "type": "appStoreVersions", "id": target,
            "attributes": {"versionString": version, "releaseType": "AFTER_APPROVAL"}}})
    else:
        target = call("POST", "/v1/appStoreVersions", {"data": {
            "type": "appStoreVersions",
            "attributes": {"platform": "IOS", "versionString": version, "releaseType": "AFTER_APPROVAL"},
            "relationships": {"app": {"data": {"type": "apps", "id": APP_ID}}}}})["data"]["id"]
    print("version", version, target)

    call("PATCH", f"/v1/appStoreVersions/{target}/relationships/build",
         {"data": {"type": "builds", "id": build}})
    for localization in call("GET", f"/v1/appStoreVersions/{target}/appStoreVersionLocalizations")["data"]:
        call("PATCH", f"/v1/appStoreVersionLocalizations/{localization['id']}", {"data": {
            "type": "appStoreVersionLocalizations", "id": localization["id"], "attributes": {"whatsNew": text}}})
        if pictures:
            put_pictures(localization["id"], pictures)

    open_ones = call("GET", f"/v1/reviewSubmissions?filter[app]={APP_ID}&filter[platform]=IOS"
                            "&filter[state]=READY_FOR_REVIEW")["data"]
    if open_ones:
        submission = open_ones[0]["id"]
    else:
        submission = call("POST", "/v1/reviewSubmissions", {"data": {
            "type": "reviewSubmissions", "attributes": {"platform": "IOS"},
            "relationships": {"app": {"data": {"type": "apps", "id": APP_ID}}}}})["data"]["id"]
    items = call("GET", f"/v1/reviewSubmissions/{submission}/items")["data"]
    if not items:
        call("POST", "/v1/reviewSubmissionItems", {"data": {"type": "reviewSubmissionItems", "relationships": {
            "reviewSubmission": {"data": {"type": "reviewSubmissions", "id": submission}},
            "appStoreVersion": {"data": {"type": "appStoreVersions", "id": target}}}}})
    call("PATCH", f"/v1/reviewSubmissions/{submission}",
         {"data": {"type": "reviewSubmissions", "id": submission, "attributes": {"submitted": True}}})
    state = call("GET", f"/v1/appStoreVersions/{target}")["data"]["attributes"]["appStoreState"]
    print(version, state)


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    main(*sys.argv[1:])
