"use server";

import _ from "lodash";

export async function renderGreeting(formData: FormData): Promise<string> {
  const name = String(formData.get("name") ?? "there");
  const layout = String(formData.get("layout") ?? "Hi <%- name %>");
  if (!/^[\w\s,!.'-]*$/.test(name)) {
    throw new Error("Unexpected characters in name");
  }
  const compiled = _.template(layout);
  const text = compiled({ name });
  return text.slice(0, 500);
}
