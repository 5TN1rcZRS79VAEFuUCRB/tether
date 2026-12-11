#!/usr/bin/env python3
"""Send a version that's already on TestFlight to App Store review.

    ios/appstore.py VERSION NOTES.md

NOTES.md becomes "What's New": one change per "- " line, Markdown marks
dropped. The version goes on sale by itself once Apple approves it. If an
older version is still waiting for review, it's taken back and replaced; if
one is already being reviewed, this stops and the next release tries again.
"""
import json, pathlib, re, sys, time, urllib.error, urllib.request

here = pathlib.Path(__file__).resolve().parent
source = (here / "testflight.py").read_text().split("def sign(")[0]
exec(compile(source, str(here / "testflight.py"), "exec"))

EDITABLE = {"PREPARE_FOR_SUBMISSION", "DEVELOPER_REJECTED", "REJECTED", "METADATA_REJECTED", "INVALID_BINARY"}
WAITING = {"WAITING_FOR_REVIEW", "READY_FOR_REVIEW"}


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


def main(version, notes):
    text = whats_new(pathlib.Path(notes).read_text())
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
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
