const API_URL = process.env.NEXT_PUBLIC_API_URL || "http://localhost:8000";

export default async function ProductPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const res = await fetch(`${API_URL}/products/${id}`, { next: { revalidate: 60 } });
  const product = await res.json();
  return <h1>{product.name}</h1>;
}
