# 43. The look of each organization and app

**Outcome:** the sign-in page looks as if it belongs to the app, and cannot be made to deceive or be unreadable.

**Read:** ADR 0008, `docs/design.md`, result of 21a (`accentFor`).

**Owns:** its modules in `store`, `api`, `console`; the templates' styles.

## Build

- Name, picture (light and dark), one colour, a line of text, links for help, terms and privacy. An app's look wins over its organization's, field by field.
- **One colour** gives all shades by the same sums on the server as in the console (one file of cases that both test against). A colour that cannot be read on is moved until it can, and the person who chose it is told.
- **Pictures** are read, limited and written anew as PNG; no SVG from outside. Served from an address of their own with a policy that runs nothing.
- **What cannot be changed:** the address bar's truth. The page always shows small and plain whose sign-in this is and which app asked. No CSS, no HTML, no script from an organization.
- Mails take the same look. A live view beside the form, at phone width too.
- Words of the pages in more than one language: the ground for it, English and one more, chosen by the browser and fixable by the app (`ui_locales`).

## Done when

Pictures of six looks, one of them ugly on purpose, over every page, with axe finding nothing. Broken, huge and disguised pictures are refused.
