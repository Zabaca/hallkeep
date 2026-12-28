// The test app on the Workers runtime, with its settings in the variable APP and its sign-ins in
// Durable Objects.

import { durableStore, HallkeepStore } from "../../dist/workers.js";
import { notes } from "./app.js";

export { HallkeepStore };

let app;

export default {
  fetch(request, env) {
    app ??= notes({ ...JSON.parse(env.APP), store: durableStore(env.STORE) });
    return app(request);
  },
};
