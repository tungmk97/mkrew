const jsonLd = {
  "@context": "https://schema.org",
  "@type": "Organization",
  name: "Example Store",
  url: "https://www.example.com",
};

export default function OrganizationSchema() {
  return (
    <script
      type="application/ld+json"
      dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd) }}
    />
  );
}
