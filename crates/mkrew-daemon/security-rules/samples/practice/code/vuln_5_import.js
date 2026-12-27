import express from "express";
const app = express();
import vm from "vm";
class Pipeline {
  constructor(scripts) {
    this.scripts = scripts;
  }
  values() {
    return this.scripts.map((script) => vm.runInNewContext(script, { a: 1 }));
  }
}
app.post("/pipeline", (req, res) => {
  res.json(new Pipeline(req.body.scripts).values());
});
