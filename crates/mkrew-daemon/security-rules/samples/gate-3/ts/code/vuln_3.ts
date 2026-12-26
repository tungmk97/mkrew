import Handlebars from "handlebars";
import ejs from "ejs";
import { z } from "zod";

const Body = z.object({
  template: z.string().max(5000),
  recipient: z.string().email(),
});

export async function POST(request: Request) {
  const { template, recipient } = Body.parse(await request.json());
  const subject = Handlebars.compile("Preview for {{recipient}}")({ recipient });
  const body = ejs.render(template, { recipient });
  return Response.json({ subject, body });
}
