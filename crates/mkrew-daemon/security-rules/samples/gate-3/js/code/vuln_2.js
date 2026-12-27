'use server';

import { getProducts } from '@/lib/products';

function compileFilter(expression) {
  return new Function('product', `return (${expression});`);
}

export async function filterProducts(formData) {
  const expression = formData.get('filter') || 'true';
  const predicate = compileFilter(expression);
  const products = await getProducts();
  return products.filter((product) => predicate(product));
}
