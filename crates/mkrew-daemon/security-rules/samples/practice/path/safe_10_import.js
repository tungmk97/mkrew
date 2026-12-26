import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const row = await db.query("select path from f where id = $1", [
    req.params.id,
  ]);
  res.sendFile(row.rows[0].path);
});
