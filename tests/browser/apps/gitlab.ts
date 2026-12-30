// What GitLab is given before it starts: gitlab.rb, and the authority of the certificates.

import { expect, type Page } from "@playwright/test";
import { appUrl, compose } from "./common.ts";

/** Of its own admin, root. */
export const password = "seven-green-boats-4711";

/** A value of the template as Ruby writes it: a list, true and false as they are, anything else quoted. */
const ruby = (value: string) => (/^(\[.*\]|true|false)$/s.test(value) ? value : JSON.stringify(value));

/** gitlab.rb with each setting of the template: a dot is one step down in the provider's entry, and a
 * name that begins with omniauth_ is a setting of its own. */
export function gitlabRb(settings: Record<string, string>): string {
  const provider: string[] = [];
  const args: string[] = [];
  const client: string[] = [];
  const own: string[] = [];
  for (const [field, value] of Object.entries(settings)) {
    const steps = field.split(".");
    const last = `${steps.at(-1)}: ${ruby(value)}`;
    if (field.startsWith("omniauth_")) own.push(`gitlab_rails['${field}'] = ${ruby(value)}`);
    else if (steps.length === 1) provider.push(last);
    else if (steps.length === 2) args.push(last);
    else client.push(last);
  }
  args.push(`client_options: { ${client.join(", ")} }`);
  provider.push(`args: { ${args.join(", ")} }`);
  return [
    `external_url '${appUrl}'`,
    "nginx['listen_port'] = 80",
    "nginx['listen_https'] = false",
    "letsencrypt['enable'] = false",
    `gitlab_rails['initial_root_password'] = '${password}'`,
    "puma['worker_processes'] = 0",
    "sidekiq['concurrency'] = 5",
    "prometheus_monitoring['enable'] = false",
    "gitlab_kas['enable'] = false",
    `gitlab_rails['omniauth_providers'] = [{ ${provider.join(", ")} }]`,
    ...own,
  ].join("\n");
}

/** Starts GitLab with this gitlab.rb, or starts it anew, and waits some minutes until its sign-in page is there. */
export async function startsWith(page: Page, gitlabRb: string) {
  process.env.GITLAB_RB = gitlabRb;
  // GitLab rewrites what is in trusted-certs, so the authority goes into the volume and is not mounted.
  const trust = "mkdir -p /etc/gitlab/trusted-certs && cp /certs/ca.crt /etc/gitlab/trusted-certs/";
  compose("run", "--rm", "--no-deps", "-T", "--entrypoint", "sh", "app", "-c", trust);
  compose("up", "--detach", "--quiet-pull", "app");
  const minutes = { timeout: 15 * 60_000, intervals: [5_000] };
  // It answers with what it had before, then reads gitlab.rb and starts its parts anew, and drops what it was asked
  // meanwhile. So a page that is there says nothing until it has said this.
  await expect.poll(() => compose("logs", "app").includes("gitlab Reconfigured!"), minutes).toBe(true);
  const answers = () => page.goto(`${appUrl}/users/sign_in`).then((answer) => answer?.status()).catch(() => 0);
  await expect.poll(answers, minutes).toBe(200);
}
