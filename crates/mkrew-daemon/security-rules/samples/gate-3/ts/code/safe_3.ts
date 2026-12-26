import Handlebars from "handlebars";
import { z } from "zod";

const template = Handlebars.compile("Hello {{name}}, your order {{order}} has shipped.");

const Body = z.object({
  name: z.string().max(80),
  order: z.string().max(40),
});

export async function POST(request: Request) {
  const data = Body.parse(await request.json());
  return Response.json({ body: template(data) });
}
