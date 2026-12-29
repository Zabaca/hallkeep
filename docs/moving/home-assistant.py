"""For a Home Assistant that moves from one login server to another, with the integration auth_oidc.

It knows each person by a hash of the issuer and their id, in its file of accounts. This puts the new
issuer in place of the old one, for whoever is given: their ids on standard input, one on each line.
The guide says when: README.md, "What each app needs". Home Assistant has to be stopped meanwhile.

    python3 home-assistant.py /config/.storage/auth OLD_ISSUER NEW_ISSUER < ids.txt

Whose id is not given stays as they are, and is named. The file from before is kept beside it.
"""

import hashlib
import json
import os
import shutil
import sys
import time

if len(sys.argv) != 4:
    sys.exit("Say the file and both issuers: home-assistant.py /config/.storage/auth OLD_ISSUER NEW_ISSUER")
path, old, new = sys.argv[1:]


def known_by(issuer, person):
    return hashlib.sha256(f"{issuer}.{person}".encode()).hexdigest()


with open(path, encoding="utf-8") as file:
    kept = json.load(file)
ids = sys.stdin.read().split()
by_now = {known_by(old, person): known_by(new, person) for person in ids}
names = {one["id"]: one["name"] for one in kept["data"]["users"]}
theirs = [one for one in kept["data"]["credentials"] if one["auth_provider_type"] == "auth_oidc"]
has = {one["data"]["sub"] for one in theirs}


def named(those):
    return ", ".join(sorted(names.get(one["user_id"]) or "somebody without a name" for one in those))


changed = [one for one in theirs if one["data"]["sub"] in by_now]
twice = [one for one in changed if by_now[one["data"]["sub"]] in has]
done = set(by_now.values())
left = [one for one in theirs if one["data"]["sub"] not in by_now and one["data"]["sub"] not in done]
if twice:
    sys.exit(
        f"Nothing was changed. These have a second account already, by the new issuer: {named(twice)}. "
        "Remove that one in Home Assistant, under Settings, People, and run this again."
    )
if not changed:
    sys.exit(
        f"Nothing was changed. {len(theirs)} accounts here come from a login server, and none fits the old issuer "
        "and these ids. Look whether the issuer is written as the login server says it, with its last slash, and "
        "whether the ids are those that it tells this app."
    )
for one in changed:
    one["data"]["sub"] = by_now[one["data"]["sub"]]
before = f"{path}.before-{time.strftime('%Y%m%d-%H%M%S')}"
shutil.copy2(path, before)
# Whole or not at all: a file that is cut off would lose every account. The copy brings its rights along.
shutil.copy2(path, f"{path}.new")
with open(f"{path}.new", "w", encoding="utf-8") as file:
    json.dump(kept, file, indent=2)
os.replace(f"{path}.new", path)
print(f"Known by the new issuer now: {len(changed)}. The file from before is {before}")
if left:
    print(f"Without an id, so they cannot sign in until it is given: {len(left)}, {named(left)}")
