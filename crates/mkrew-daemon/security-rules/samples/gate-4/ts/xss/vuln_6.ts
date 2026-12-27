import express, { Request, Response } from "express";

export const pages = express.Router();
pages.use(express.urlencoded({ extended: false }));

function layout(title: string, content: string): string {
  return `<html><head><title>${title}</title></head><body>${content}</body></html>`;
}

pages.post("/feedback", (req: Request, res: Response) => {
  const name = String(req.body.name ?? "friend");
  res.send(layout("Thank you", `<p>Thanks for the feedback, ${name}!</p>`));
});
