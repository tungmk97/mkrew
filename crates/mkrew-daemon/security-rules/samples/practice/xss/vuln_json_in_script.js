import express from "express";
const app = express();
app.get("/r", async (req, res) => {
res.send("<script>var d = " + JSON.stringify(req.query.d) + "</script>");
});
