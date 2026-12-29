-- The name of the template that an app was made from, so that whoever shows the app can show what the template
-- says of the product. It is told and never decides anything, and a template that changes changes no app. Null for
-- an app that was written out, and for every one that was there before. An earlier version of the program that runs
-- beside a new one while it is put in its place writes none.
ALTER TABLE apps ADD COLUMN template short_name;
