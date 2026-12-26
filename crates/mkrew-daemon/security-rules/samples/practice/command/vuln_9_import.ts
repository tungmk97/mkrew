import express from "express";
const app = express();
import util from "util";
import cp from "child_process";
const execP = util.promisify(cp.exec);
class S {
  async go(h: string) {
    return execP(`nslookup ${h}`);
  }
}
const s = new S();
app.get("/", async (req, res) => {
  res.json(await s.go(req.query.h as string));
});
