const Fastify = require('fastify') as typeof import('fastify').default;
const axios = require('axios') as typeof import('axios').default;

const app = Fastify();

interface ImportBody {
  source: { url: string; token?: string };
}

class CatalogImporter {
  async download({ url, token }: ImportBody['source']) {
    const headers = token ? { Authorization: `Token ${token}` } : {};
    const response = await axios.request({ method: 'GET', url, headers });
    return response.data;
  }
}

app.post<{ Body: ImportBody }>('/catalog/import', async (request) => {
  const catalog = await new CatalogImporter().download(request.body.source);
  return { items: Array.isArray(catalog) ? catalog.length : 0 };
});

module.exports = app;
