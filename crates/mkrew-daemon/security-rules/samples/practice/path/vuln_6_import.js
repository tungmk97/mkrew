import express from "express";
const app = express();
app.post("/u", upload.single("f"), (req, res) => {
  fs.renameSync(req.file.path, path.join("up", req.file.originalname));
  res.end();
});
