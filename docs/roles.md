# What each role may do

This is made from `crates/core/src/roles.rs` by `HALLKEEP_WRITE=1 cargo test -p hallkeep-core table_of_roles`.

These are the roles inside Hallkeep. A role in an app is the app's own and means nothing here, whatever it is called. Everyone in an organization is at least a member, who opens the apps they were given access to and sees nothing else. What people do with their own sign-in methods and sessions takes no role.

| | owner | admin | helper | auditor | member |
|---|---|---|---|---|---|
| See the organization, its people, groups, apps, access, agents and sign-in rules | yes | yes | yes | yes |  |
| Read and export the audit log, ask why somebody did not get into an app, and try an app | yes | yes | yes | yes |  |
| Start a recovery for someone who cannot sign in, without seeing the link | yes | yes | yes |  |  |
| Change the settings and the sign-in rules | yes | yes |  |  |  |
| Invite people, end memberships, and give and take roles up to their own | yes | yes |  |  |  |
| Add, change and remove groups and who is in them | yes | yes |  |  |  |
| Add, change and remove apps and their roles, and open them to other organizations | yes | yes |  |  |  |
| Give and take access to apps | yes | yes |  |  |  |
| Make and end keys for agents, up to their own role | yes | yes |  |  |  |
| Give or take a role, end a membership, or make or end a key | up to owner | up to admin |  |  |  |

Nobody gives, takes or changes a role above their own, whoever it is about and by whichever way: directly, through a group, or with a key. What concerns someone with a higher role is out of reach as a whole. The last owner who can act cannot be removed, nor lose the role. Whoever has left holds no role any more, and what they had in an app is still theirs: to give it to somebody else takes a role that reaches the one they left with. Where the log does not go back that far, it takes an owner.

A key never does more than whoever made it may do at that moment. When its maker loses a role, the key does as much less, and when they are given it back, as much more. When its maker leaves the organization or is disabled, the key is refused with `key_maker_gone`, and someone else has to make a new one; coming back does not wake it. A key that was made with a key goes back to the same person, however many keys lie between, and is not more than the agent whose key made it either. Taking a role answers with the keys that do less from then on. Only a key that was made at the machine, by whoever runs Hallkeep, has no maker to follow. Ending a key does not end those that were made with it, so that an agent can change its own key without a gap.
