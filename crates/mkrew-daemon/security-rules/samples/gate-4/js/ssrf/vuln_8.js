import { request as httpRequest } from 'undici';

class ServiceProxy {
  constructor(headers) {
    this.headers = headers;
  }

  async forward(host, resource) {
    const { statusCode, body } = await httpRequest(`http://${host}/api/${resource}`, {
      headers: this.headers,
    });
    return { statusCode, payload: await body.text() };
  }
}

export default async function routes(fastify) {
  const proxy = new ServiceProxy({ 'x-internal': '1' });
  fastify.get('/proxy/:resource', async (request) =>
    proxy.forward(request.headers['x-backend'], request.params.resource),
  );
}
