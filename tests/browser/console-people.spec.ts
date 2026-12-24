import { pictures } from "./console.ts";

pictures(async ({ look, people }) => {
  await look("person", `?open=person.${people.get("Ana Duarte")}`);
});
