// Somebody of a customer is invited from Notes, by Notes' own key at Hallkeep.
//
// - The key stays on this server. With it one can invite people at every customer of Notes, and read what an
//   admin of Northwind Dental reads, so no page and no customer ever has it.
// - It is made for Notes alone, and changes nothing of another app.
// - Whoever is invited reads: no role is sent. So whoever writes notes lets nobody do more than read, and who
//   writes is for the customer's admins to say, in their own pages at Hallkeep.
// - What an admin there took away stays away: Hallkeep refuses to invite them, and Notes says whom to ask.

/** `app` is where Hallkeep's API has Notes: `<issuer>/api/v1/organizations/<who makes it>/apps/notes`. */
export interface AtHallkeep {
  app: string;
  key: string;
}

/** Says what is wrong, or nothing once the invitation is made. `organization` is the session's, never the form's. */
export async function invite({ app, key }: AtHallkeep, organization: string, address: string): Promise<string | undefined> {
  let answer: Response;
  try {
    answer = await fetch(`${app}/customers/${organization}/invitations`, {
      method: "POST",
      headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
      body: JSON.stringify({ address }),
      signal: AbortSignal.timeout(10_000),
    });
  } catch {
    // It can have come through all the same. Asking twice does no harm.
    return "Hallkeep did not answer, so it is not known whether they were invited. Try again.";
  }
  if (answer.ok) return undefined;
  const { code, reference } = (await answer.json().catch(() => ({}))) as { code?: string; reference?: string };
  switch (code) {
    case "their_admin_decides":
      return "Only an admin of your organization can let them in. Nobody was invited.";
    case "too_many_letters":
      return "Too many letters went out today. Nobody was invited. Try again tomorrow.";
    case "no_mail_server":
      return "This Hallkeep has no mail server, so it can invite nobody from here.";
  }
  if (answer.status === 422) return "That is no email address that a letter can go to. Nobody was invited.";
  // For whoever runs Notes: `hallkeep explain` says more by the reference.
  console.error(`Hallkeep refused an invitation: ${answer.status} ${code ?? ""} ${reference ?? ""}`);
  return "They could not be invited. Whoever runs Notes finds the reason in its log.";
}
