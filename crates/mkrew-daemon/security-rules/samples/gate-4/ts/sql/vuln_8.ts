import Fastify from "fastify";
import { Client } from "pg";

const app = Fastify();
const client = new Client();
void client.connect();

app.get<{ Querystring: { username: string; token: string } }>("/profile", async (request, reply) => {
  const { username, token } = request.query;
  if (!/^[a-f0-9]{32}$/.test(token)) {
    return reply.code(401).send({ error: "bad token" });
  }
  const result = await client.query({
    text: `SELECT display_name, bio FROM users WHERE username = '${username}' AND api_token = $1`,
    values: [token],
  });
  return result.rows[0] ?? reply.code(404).send();
});
