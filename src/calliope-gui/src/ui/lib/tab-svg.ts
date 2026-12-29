/**
 * Turns the SVG text of a tab row into an element that the content security policy accepts and that is
 * safe although the tab file is untrusted: `style` attributes are applied through CSSOM, and only the
 * elements alphaTab draws with are kept, without event handlers and links.
 */

const SVG_NS = 'http://www.w3.org/2000/svg';
const ELEMENTS = new Set(['svg', 'g', 'path', 'rect', 'text', 'tspan']);

/** Renames ` style=` to ` data-s=` inside tags. Texts are escaped, so `<` and `>` only occur around tags. */
function renameStyles(svg: string): string {
  return svg.replace(/<[^>]*>/g, (tag) => tag.replace(/(\s)style=/g, '$1data-s='));
}

function clean(element: Element): void {
  for (const attribute of [...element.attributes]) {
    const name = attribute.localName.toLowerCase();
    if (name.startsWith('on') || name === 'href' || name === 'style') element.removeAttributeNode(attribute);
  }
  for (const child of [...element.childNodes]) {
    if (child.nodeType === Node.TEXT_NODE) continue;
    const kept = child as Element;
    if (child.nodeType === Node.ELEMENT_NODE && kept.namespaceURI === SVG_NS && ELEMENTS.has(kept.localName)) clean(kept);
    else child.remove();
  }
}

export function tabSvg(text: string): SVGSVGElement {
  // The content of a template is inert: nothing in it runs or loads.
  const template = document.createElement('template');
  template.innerHTML = renameStyles(text);
  const root = template.content.firstElementChild;
  if (!root || root.namespaceURI !== SVG_NS || root.localName !== 'svg') throw new Error('not an SVG');
  clean(root);
  const svg = document.adoptNode(root) as SVGSVGElement;
  for (const element of [svg, ...svg.querySelectorAll<SVGElement>('[data-s]')]) {
    const css = element.getAttribute('data-s');
    if (css === null) continue;
    element.removeAttribute('data-s');
    element.style.cssText = css;
  }
  return svg;
}
