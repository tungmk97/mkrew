import { redirect, notFound } from 'next/navigation';
import { findByLegacyCode } from '@/lib/catalog';

export default async function LegacyProductPage({ searchParams }) {
  const { code } = await searchParams;
  const product = code ? await findByLegacyCode(code) : null;

  if (!product) notFound();

  redirect(`/products/${encodeURIComponent(product.slug)}`);
}
