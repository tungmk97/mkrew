import express from "express";
const app = express();
app.get("/r", async (req, res) => {
const f = req.query.f; if (!isImage(f)) return res.end(); res.json({ t: fs.readFileSync("up/" + f, "utf8") });
});
