const express = require("express");
const app = express();
const Database = require("better-sqlite3");
class Store {
  db = new Database("a.db");
  find(name: string) {
    return this.db.prepare("SELECT * FROM t WHERE n = '" + name + "'").all();
  }
}
const store = new Store();
app.get("/f", (req: any, res: any) => {
  const sql = "DELETE FROM t WHERE n = '" + req.query.n + "'";
  store.db.exec(sql);
  res.end();
});
