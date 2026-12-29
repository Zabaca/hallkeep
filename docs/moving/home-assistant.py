"""For a Home Assistant that moves from one login server to another, with the integration auth_oidc.

It knows each person by a hash of the issuer and their id, in its file of accounts. This puts the new
issuer in place of the old one, of whoever is given: their ids on standard input, one on each line.
The guide says when: README.md, "What each app needs". Home Assistant has to be stopped meanwhile.

    python3 home-assistant.py /config/.storage/auth OLD_ISSUER NEW_ISSUER < ids.txt

It writes nothing unless it finds everybody who has such an account, and it keeps the file from before.
"""

import hashlib
import json
import shutil
import sys

if len(sys.argv) != 4:
    sys.exit("Say the file and both issuers: home-assistant.py /config/.storage/auth OLD_ISSUER NEW_ISSUER")
path, old, new = sys.argv[1:]


def known_by(issuer, person):
    return hashlib.sha256(f"{issuer}.{person}".encode()).hexdigest()


with open(path, encoding="utf-8") as file:
    kept = json.load(file)
by_now = {known_by(old, person): known_by(new, person) for person in sys.stdin.read().split()}
theirs = [one["data"] for one in kept["data"]["credentials"] if one["auth_provider_type"] == "auth_oidc"]
unknown = [one for one in theirs if one["sub"] not in by_now]
if not theirs or unknown:
    sys.exit(
        f"Nothing was changed. {len(theirs)} accounts here come from a login server, and of {len(unknown)} no id was "
        "given that fits the old issuer. Look whether it is written as the login server says it, with its last slash, "
        "and whether the ids are those that it tells this app."
    )
for one in theirs:
    one["sub"] = by_now[one["sub"]]
shutil.copy2(path, f"{path}.before")
with open(path, "w", encoding="utf-8") as file:
    json.dump(kept, file, indent=2)
print(f"{len(theirs)} accounts are known by the new issuer now. The file from before is {path}.before")
