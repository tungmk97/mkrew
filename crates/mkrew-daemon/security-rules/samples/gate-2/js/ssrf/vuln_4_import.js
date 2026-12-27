import { NextResponse } from 'next/server';

function tenantEndpoint(tenant, resource) {
  return `https://${tenant}.api.internal.example.com/v1/${resource}`;
}

export async function GET(request) {
  const tenant = request.headers.get('x-tenant') ?? 'public';
  const upstream = await fetch(tenantEndpoint(tenant, 'settings'), {
    headers: { authorization: `Bearer ${process.env.SERVICE_TOKEN}` },
  });

  const settings = await upstream.json();
  return NextResponse.json(settings);
}
