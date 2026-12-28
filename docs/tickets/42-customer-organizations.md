# 42. The customers of an app, as organizations of their own

**Outcome:** a business that signs up to an app invites its own colleagues, sets its own rules, and never needs the app's makers for it.

**Read:** ADR 0002 with its amendments; result of 14.

**Owns:** its modules in `signin`, `store`, `api`, `console`; refusals R17, R19 as far as they are changed.

## Build

- **Made by the app** through the API (with a field for the app's own id for it, never a chosen id) or by the first person who signs up. It gets the app opened to it.
- **What an app may do in such an organization** is written down in one table: what it needs to work, and never sign-in methods or who its owner is. It ends when that organization ends the app.
- **Their own admin pages,** in the console, with only what a customer's admin needs, in the app's look; a link into them that an app can put in its own settings.
- **Signing in** with several organizations: choosing one, remembering it for the app, `organization` in the request and in the tokens, switching without signing in again when the rules allow it.
- **A domain that was proven** (by a DNS record) lets new people with such an address join, if the organization says so. Proving one does not take over people who are here already, and says nothing about them.
- **Whoever changes something at a customer asks the door again, inside its own transaction.** What `decide_for_customer` said was true at one moment. So the change enters the customer, waits for it as every change does, and then asks the same questions once more: is the key still good, does it name the app, was the opening made for the app, is the app on, has the customer not ended. Test: while the change waits, the key is ended, the app closed there, the app turned off, the customer ended. Each time it is refused and nothing is written, also not in the log.
- **The page on which an owner ends their organization.** The rest is there (40-3, [ADR 0002](../adr/0002-everything-belongs-to-an-organization.md)): the route, 30 days in which the operator can bring it back, the removal. The page offers the export and the audit log first, says until when it can come back and who can do that, and asks for the short name.
- **An offer cannot dodge a no** (review of 14): an organization that offers an app can take the offer back and make it again, so that a refusal of the one that was seen answers `offer_not_found` and no day without offers begins. Once others than the operator can make organizations, a refusal of an offer that was taken back a short while ago counts too.

## Done when

The example app of 46 runs with two customers whose people overlap in one person, and the walking tests pass from each side and from the app's maker's. The app's key tries every route in a customer's organization and the table is what it finds.
