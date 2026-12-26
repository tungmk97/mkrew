export default async function ProductPage({ params }) {
  const { slug } = await params;
  const jsonLd = {
    '@context': 'https://schema.org',
    '@type': 'Product',
    name: decodeURIComponent(slug).replace(/-/g, ' '),
  };

  return (
    <main>
      <h1>{jsonLd.name}</h1>
      <script
        type="application/ld+json"
        dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd).replace(/</g, '\\u003c') }}
      />
    </main>
  );
}
