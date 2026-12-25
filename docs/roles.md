# What each role may do

This is made from `crates/core/src/roles.rs` by `HALLKEEP_WRITE=1 cargo test -p hallkeep-core table_of_roles`.

These are the roles inside Hallkeep. A role in an app is the app's own and means nothing here, whatever it is called. Everyone in an organization is at least a member, who opens the apps they were given access to and sees nothing else. What people do with their own sign-in methods and sessions takes no role.

| | owner | admin | helper | auditor | member |
|---|---|---|---|---|---|
| See the organization, its people, groups, apps, access, agents and sign-in rules | yes | yes | yes | yes |  |
| Read and export the audit log | yes | yes | yes | yes |  |
| Start a recovery for someone who cannot sign in, without seeing the link | yes | yes | yes |  |  |
| Change the settings and the sign-in rules | yes | yes |  |  |  |
| Invite people, end memberships, and give and take roles up to their own | yes | yes |  |  |  |
| Add, change and remove groups and who is in them | yes | yes |  |  |  |
| Add, change and remove apps and their roles, and open them to other organizations | yes | yes |  |  |  |
| Give and take access to apps | yes | yes |  |  |  |
| Make and end keys for agents, up to their own role | yes | yes |  |  |  |
| Give or take a role, end a membership, or make or end a key | up to owner | up to admin |  |  |  |

Nobody gives, takes or changes a role above their own, whoever it is about and by whichever way: directly, through a group, or with a key. What concerns someone with a higher role is out of reach as a whole. The last owner who can act cannot be removed, nor lose the role.
