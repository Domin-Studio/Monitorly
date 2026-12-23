const KEYS = ["data-block", "data-column", "data-section"];

function keyOf(node: Node): string | null {
  if (node.nodeType !== Node.ELEMENT_NODE) return null;
  for (const name of KEYS) {
    const id = (node as Element).getAttribute(name);
    if (id) return `${name}:${id}`;
  }
  return null;
}

function syncAttributes(from: Element, to: Element): void {
  for (const { name } of [...from.attributes])
    if (!to.hasAttribute(name) && !name.startsWith("data-ed-")) from.removeAttribute(name);
  for (const { name, value } of to.attributes)
    if (from.getAttribute(name) !== value) from.setAttribute(name, value);
}

/**
 * Updates `from` in place until it equals `to`. Unchanged elements stay in the document, so images do
 * not reload, disclosure widgets keep their state and the canvas does not flicker between renders.
 * Sections, columns and blocks are recognised by ID wherever they were before.
 */
export function morph(from: Element, to: Element): void {
  const known = new Map<string, Element>();
  for (const element of from.querySelectorAll(KEYS.map((k) => `[${k}]`).join()))
    known.set(keyOf(element)!, element);
  update(from, to, known);
}

function update(from: Element, to: Element, known: Map<string, Element>): void {
  if (from.isEqualNode(to)) return;
  syncAttributes(from, to);
  const doc = from.ownerDocument;
  // The next child is looked up each time: updating a child may take keyed elements from this level.
  let last: ChildNode | null = null;
  const next = (): ChildNode | null => (last ? last.nextSibling : from.firstChild);

  for (const wanted of [...to.childNodes]) {
    const key = keyOf(wanted);
    const cursor = next();
    let match: ChildNode | null = null;
    if (key) match = known.get(key) ?? null;
    else if (cursor && cursor.nodeName === wanted.nodeName && !keyOf(cursor)) match = cursor;

    if (!match || match.nodeName !== wanted.nodeName || match.contains(from)) {
      match = doc.importNode(wanted, !(wanted instanceof Element) || !hasKeys(wanted)) as ChildNode;
      from.insertBefore(match, cursor);
      if (wanted instanceof Element && hasKeys(wanted)) update(match as Element, wanted, known);
    } else {
      if (match !== cursor) from.insertBefore(match, cursor);
      if (match.nodeType === Node.ELEMENT_NODE) update(match as Element, wanted as Element, known);
      else if (match.nodeValue !== wanted.nodeValue) match.nodeValue = wanted.nodeValue;
    }
    if (key) known.delete(key);
    last = match;
  }
  for (let rest = next(); rest; rest = next()) rest.remove();
}

/** A new container is filled step by step, so known elements inside it are reused. */
const hasKeys = (element: Element): boolean =>
  element.querySelector(KEYS.map((k) => `[${k}]`).join()) !== null;
