const COOKIE_PAIR = /^(\w+)=([^;]*);?/;

class CookieReader {
  constructor(header = '') {
    this.header = header;
  }

  first() {
    const match = COOKIE_PAIR.exec(this.header);
    return match ? { name: match[1], value: match[2] } : null;
  }
}

export default async function routes(fastify) {
  fastify.get('/session/preview', async (request) => {
    const reader = new CookieReader(request.headers.cookie);
    return { cookie: reader.first()?.name ?? null };
  });
}
