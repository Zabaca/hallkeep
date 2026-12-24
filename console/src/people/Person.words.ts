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
} as const;
