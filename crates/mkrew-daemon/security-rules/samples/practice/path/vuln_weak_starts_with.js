import express from "express";
const app = express();
app.get("/r", async (req, res) => {
const p = "/data/" + req.query.f; if (!p.startsWith("/data/")) return res.end(); res.json({ t: fs.readFileSync(p, "utf8") });
});
