const Koa = require("koa");
const app = new Koa();
app.use(async (ctx: any) => {
  ctx.type = "html";
  ctx.body = "<p>" + ctx.query.q + "</p>";
});
