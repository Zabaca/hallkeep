export const words = {
  people: "People",
  kind: "Person",
  left: "They have left. What is here is what is known of them from then.",
  facts: "About them",
  address: "Address",
  roles: "Role in Hallkeep",
  joined: "Here since",
  ended: "Left",
  groups: { title: "Groups", none: "They are in no group" },
  apps: {
    title: "Apps given to them by name",
    none: "None. They may still open some through a group.",
  },
  as: (role: string) => `as ${role}`,
  lately: "What happened lately",
  told: {
    role_given: "gave {to} the role {role}",
    role_taken: "took the role {role} from {from}",
    membership_ended: "ended the membership of {member}",
  },
  fixes: {
    person_not_found: "They may have left meanwhile. Find them again by their name.",
  },
} as const;
