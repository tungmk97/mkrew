import Koa from "koa";
import fs from "fs";
import path from "path";
const app = new Koa();
app.use(async (ctx) => {
  const name = path.basename(ctx.query.file);
  const file = path.join("/srv/exports", name);
  ctx.type = "text/csv";
  ctx.body = fs.createReadStream(file);
});
