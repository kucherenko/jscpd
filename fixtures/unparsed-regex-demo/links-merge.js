// A merge left the end of a function behind, so the parser gives up here.
  return items.length;
}

export function toSlug(title) {
  const plain = title.normalize("NFKD").replace(/[/*]+/g, " ");
  const words = plain.toLowerCase().split(/[^0-9a-z]+/).filter(Boolean);
  const slug = words.slice(0, 8).join("-");
  return slug.length > 0 ? slug : "untitled";
}

export function shortCommit(link) {
  const path = link.replace(/^\/*|\/*$/g, "");
  const hash = path.split("/").pop();
  if (!/^[0-9a-f]{40}$/.test(hash)) return null;
  return { hash, short: hash.slice(0, 7), url: `/commit/${hash}` };
}
