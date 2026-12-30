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


try:
    with open(path, encoding="utf-8") as file:
        kept = json.load(file)
except PermissionError:
    sys.exit(f"Nothing was changed. You may not read {path}. Run this as whoever Home Assistant runs as, or as root.")
ids = [line.strip() for line in sys.stdin.read().splitlines() if line.strip()]
by_now = {known_by(old, person): known_by(new, person) for person in ids}
names = {one["id"]: one["name"] for one in kept["data"]["users"]}
theirs = [one for one in kept["data"]["credentials"] if one["auth_provider_type"] == "auth_oidc"]
owner_of = {one["data"]["sub"]: one["user_id"] for one in theirs}


def named(user):
    return f"{names.get(user) or 'somebody without a name'} (ID {user})"


def since(user):
    """It keeps no date of an account, but one of each sign-in that is still good."""
    dates = [one["created_at"][:10] for one in kept["data"].get("refresh_tokens", []) if one["user_id"] == user]
    return f"oldest sign-in that is still good: {min(dates)}" if dates else "no sign-in that is still good"


def is_as_written():
    """Whether the file is in the order in which Home Assistant writes it: everybody as they were made, the owner
    first, and what belongs to them in the same order. Otherwise somebody sorted it, and it does not say who was first.
    """
    place = {one["id"]: number for number, one in enumerate(kept["data"]["users"])}
    for things in (kept["data"]["credentials"], kept["data"].get("refresh_tokens", [])):
        places = [place.get(one["user_id"], -1) for one in things]
        if -1 in places or places != sorted(places):
            return False
    owns = [one.get("is_owner", False) for one in kept["data"]["users"] if not one.get("system_generated")]
    return True not in owns[1:]


found = [one for one in theirs if one["data"]["sub"] in by_now]
# Who is known by both already, as one and the same, needs nothing.
changed = [one for one in found if owner_of.get(by_now[one["data"]["sub"]]) != one["user_id"]]
twice = [one for one in changed if by_now[one["data"]["sub"]] in owner_of]
right, wrong, unknown = [], [], []
order = [one["id"] for one in kept["data"]["users"]]
for one in twice:
    second = owner_of[by_now[one["data"]["sub"]]]
    both = [f"{named(user)}, by {by} ({since(user)})" for user, by in ((one["user_id"], old), (second, new))]
    if not is_as_written():
        unknown.append(f"  {both[0]}, and {both[1]}")
    elif order.index(second) < order.index(one["user_id"]):
        # The issuer does not tell which one was first: on the way back it is the other way round.
        right.append((second, f"  {both[1]}: it was there first, and needs nothing. {both[0]} came later."))
        changed.remove(one)
    else:
        wrong.append(f"  Keep {both[0]}: it was there first, so what was theirs is in it.\n  Remove {both[1]}: it came later.")
if unknown:
    sys.exit(
        "Nothing was changed. These people have two accounts, one by each login server, and this file is not in the "
        "order in which Home Assistant writes it, so it does not say which one was first:\n"
        + "\n".join(unknown)
        + "\nLook into a copy of this file or a backup from before the move: the ID that is in it is theirs. Without one, "
        "start Home Assistant and have them say which of the two has their things. Remove neither before you know. "
        f"Then copy {path} to a safe place, and remove the other under Settings, People, Users, by its ID. "
        "Stop Home Assistant, and run this again."
    )
if wrong:
    sys.exit(
        "Nothing was changed. These people have two accounts, one by each login server:\n"
        + "\n".join(wrong)
        + f"\nCopy {path} to a safe place first. Then start Home Assistant, look whether they have anything in the later "
        "one that they need, and remove it under Settings, People, Users, by its ID, since both can have the same name. "
        "Stop Home Assistant, and run this again."
    )
fine = [user for user, _ in right]
done = [one for one in theirs if one["data"]["sub"] in by_now.values() and one["user_id"] not in fine]
left = [one for one in theirs if one not in found and one["data"]["sub"] not in by_now.values()]
already = "".join(f"{line}\n" for _, line in right)
if already:
    already = f"These people have two accounts, and get into the right one:\n{already}"
if done:
    # Whether they are from a run before, or from somebody who signed in too early, nothing here can tell.
    already += (
        f"By {new} already, before this run: {', '.join(named(one['user_id']) for one in done)}. That is right if a "
        "run before changed them. If not, that account was made as they signed in too early, and what was theirs is in "
        "an older one. If that was removed, it is only in a copy of this file from before, or in a backup."
    )
already = already.strip()
if not changed and already:
    sys.exit(f"Nothing was changed. {already}")
if not changed:
    sys.exit(
        f"Nothing was changed. {len(theirs)} accounts here come from a login server, and none fits the old issuer "
        "and these ids. Look whether the issuer is written as the login server says it, with its last slash, and "
        "whether the ids are those that it tells this app."
    )
for one in changed:
    one["data"]["sub"] = by_now[one["data"]["sub"]]


def copy_to(copy):
    """With its rights and its owner: Home Assistant may run as somebody who cannot read what is root's."""
    shutil.copy2(path, copy)
    of = os.stat(path)
    try:
        os.chown(copy, of.st_uid, of.st_gid)
    except PermissionError:
        os.remove(copy)
        sys.exit(f"Nothing was changed. {path} belongs to somebody else. Run this as them, or as root.")


before = f"{path}.before-{time.strftime('%Y%m%d-%H%M%S')}"
copy_to(before)
# Whole or not at all: a file that is cut off would lose every account.
copy_to(f"{path}.new")
with open(f"{path}.new", "w", encoding="utf-8") as file:
    json.dump(kept, file, indent=2)
os.replace(f"{path}.new", path)
print(f"Changed to the new issuer: {len(changed)}. The file from before is {before}")
if already:
    print(already)
if left:
    those = ", ".join(named(one["user_id"]) for one in left)
    print(f"No id was given of {those}. They stay as they are: unless they were changed before, they cannot sign in.")
