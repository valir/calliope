import { afterEach, describe, expect, it, vi } from 'vitest';
import { tabSvg } from './tab-svg';

const svg = (inner: string, attributes = ''): string =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="10px" height="10px"${attributes}>${inner}</svg>`;

afterEach(() => vi.restoreAllMocks());

describe('tabSvg', () => {
  it('gives the parser no style attribute and applies the styles through CSSOM', () => {
    const parsed = vi.spyOn(Element.prototype, 'innerHTML', 'set');
    const out = tabSvg(
      svg(
        `<path d="M0,0" style="stroke: none"/><g class="at"><text x="1" style='stroke: none; font:14px Arial'>3</text></g>`,
      ),
    );
    expect(parsed).toHaveBeenCalledOnce();
    expect(parsed.mock.calls[0][0]).not.toContain('style=');
    expect(out.querySelector('path')!.style.stroke).toBe('none');
    expect(out.querySelector('text')!.style.fontSize).toBe('14px');
    expect(out.querySelector('[data-s]')).toBeNull();
    expect(out.ownerDocument).toBe(document);
    expect(out.namespaceURI).toBe('http://www.w3.org/2000/svg');
  });

  it('removes everything alphaTab does not draw with and leaves texts unchanged', () => {
    const out = tabSvg(
      svg(
        [
          '<script>window.hostile = 1</script>',
          '<style>* { display: none }</style>',
          '<image href="http://example.invalid/x.png"/>',
          '<a href="javascript:alert(1)"><text>link</text></a>',
          '<foreignObject><div onclick="x()">html</div></foreignObject>',
          '<!-- comment -->',
          '<g onclick="alert(1)" ONLOAD="x()" xlink:href="#a" href="#b">',
          '<rect x="1" onmouseover="x()"/><rect/style="position: fixed"/>',
          '<text>a style=b &lt;script&gt; &amp; <tspan>c</tspan></text>',
          '</g>',
        ].join(''),
        ' onload="alert(1)"',
      ),
    );
    const elements = [out, ...out.querySelectorAll('*')];
    expect(elements.map((e) => e.localName)).toEqual(['svg', 'g', 'rect', 'rect', 'text', 'tspan']);
    for (const element of elements) {
      for (const { localName } of element.attributes) expect(localName).not.toMatch(/^on|^href$|^style$/);
    }
    expect(out.querySelector('text')!.textContent).toBe('a style=b <script> & c');
    expect(out.innerHTML).not.toContain('comment');
    expect((window as unknown as { hostile?: number }).hostile).toBeUndefined();
  });

  it('refuses what is not an SVG', () => {
    expect(() => tabSvg('<img src="x" onerror="x()">')).toThrow('not an SVG');
    expect(() => tabSvg('')).toThrow('not an SVG');
  });
});
