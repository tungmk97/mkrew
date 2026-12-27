import Koa from "koa";
import { exec } from "node:child_process";
const app = new Koa();
function lookup(host: string) {
  exec("nslookup " + host);
}
app.use(async (ctx) => {
  lookup(ctx.query.host as string);
});
