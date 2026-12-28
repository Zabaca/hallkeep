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
- Ending an organization: what goes, what is kept for how long, an export first.
- **An app's own server makes customers by itself** only after a person has said so once for that app: the switch in 41, built by whichever of the two builds the route.
- **The page for a yes to a new customer** says that the customer is not made yet, and of which organization its owner can change everything: of the new one, and not of this one. The request keeps the id of the customer to be made, so that the yes makes what was shown.
- **Whoever was ended at a customer stays out by every way that asks no admin there:** an invitation by the app's key is refused for an address that somebody left with (`Tx::who_left`), since the key speaks for no admin of the customer, and a domain that was proven brings none of them back. A test for each.
- **An offer cannot dodge a no** (review of 14): an organization that offers an app can take the offer back and make it again, so that a refusal of the one that was seen answers `offer_not_found` and no day without offers begins. Once others than the operator can make organizations, a refusal of an offer that was taken back a short while ago counts too.
  - **Built (42a, 2026-12-28, migration 0053).** What is taken back is kept for a day for the organization that it was made to (`offers_taken_back`, written by the database, whichever way it is taken back). Accepting it answers `offer_not_found`; refusing it counts as any no does. It is in no list, so it takes its id: the one that was on a page or in a command.

## Done when

The example app of 46 runs with two customers whose people overlap in one person, and the walking tests pass from each side and from the app's maker's. The app's key tries every route in a customer's organization and the table is what it finds.
