import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const keys = Object.keys(req.body).filter((k) => ALLOWED.includes(k));
  const set = keys.map((k, i) => `${k} = $${i + 1}`).join(", ");
  await pool.query(
    `UPDATE t SET ${set}`,
    keys.map((k) => req.body[k]),
  );
});
