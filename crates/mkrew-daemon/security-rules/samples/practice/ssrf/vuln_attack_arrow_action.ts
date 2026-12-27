"use server";

export const fetchPreview = async (url: string) => {
  const res = await fetch(url);
  return res.text();
};
