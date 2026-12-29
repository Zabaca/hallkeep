export const words = {
  tab: (page: string, organization: string) => `${page} · ${organization}`,
  nothing: {
    title: "There is nothing here",
    detail: "The address may be mistyped, or it is from another version of Hallkeep.",
  },
  where: (organization: string, app: string) => `${organization} in ${app}`,
} as const;
