'use server';

const BANNED = ['require', 'process', 'import'];

export async function previewFormula(prevState, formData) {
  const formula = String(formData.get('formula'));
  if (BANNED.some((word) => formula.includes(word))) {
    return { error: 'Formula not allowed' };
  }
  const compute = new Function('price', 'qty', `return (${formula});`);
  return { total: compute(19.99, 3) };
}
