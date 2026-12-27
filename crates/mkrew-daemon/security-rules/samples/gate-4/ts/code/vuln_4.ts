import express, { Request, Response } from "express";
import ejs from "ejs";

export const mailer = express.Router();
mailer.use(express.json());

mailer.post("/preview", (req: Request, res: Response) => {
  const { template, recipient } = req.body as { template: string; recipient: string };
  const text = ejs.render(template, { recipient });
  res.json({ text });
});
