import test from 'node:test';
import assert from 'node:assert/strict';
import { createWikiSourceResolver, parseDocumentLinks, parseDocumentSources } from '../../../client/agent.ts';

const WIKI = 'https://fixture.feishu.cn/wiki/node_fixture';
const DOCX = 'https://fixture.feishu.cn/docx/doc_direct';
const resolution = { documentId: 'doc_actual_token', sourceUrl: WIKI, sourceType: 'wiki', nodeToken: 'node_fixture', title: 'Synthetic document' };

test('one explicit wiki resolution uses the returned docx token and retains the original wiki source', () => {
  const links = `${DOCX}?share=fixture#position\n${WIKI}/?share=fixture#position`;
  assert.deepEqual(parseDocumentLinks(links), { sources: { doc_direct: DOCX }, wikiSourceUrl: WIKI });
  assert.deepEqual(parseDocumentSources(links, { wikiResolution: resolution }), { doc_direct: DOCX, doc_actual_token: WIKI });
  assert.throws(() => parseDocumentSources(WIKI), /先点击「解析知识库链接」/);
});

test('saved wiki mappings remain usable only for the exact unchanged source and never infer a docx URL', () => {
  const savedDocumentSources = { doc_actual_token: WIKI };
  assert.deepEqual(parseDocumentSources(WIKI, { savedDocumentSources }), savedDocumentSources);
  assert.throws(() => parseDocumentSources('https://fixture.feishu.cn/wiki/node_other', { savedDocumentSources }), /先点击「解析知识库链接」/);
  assert.throws(() => parseDocumentSources(WIKI, { savedDocumentSources: { doc_other: WIKI, doc_actual_token: WIKI } }), /先点击「解析知识库链接」/);
  assert.throws(() => parseDocumentSources(WIKI, { savedDocumentSources: { doc_actual_token: 'https://fixture.feishu.cn/docx/doc_actual_token' } }), /先点击「解析知识库链接」/);
});

test('source conflicts, multiple wiki nodes and more than ten documents are refused', () => {
  assert.throws(() => parseDocumentSources(`${DOCX}\nhttps://other.feishu.cn/docx/doc_direct`), /不同来源/);
  assert.throws(() => parseDocumentSources(`https://fixture.feishu.cn/docx/doc_actual_token\n${WIKI}`, { wikiResolution: resolution }), /不同来源/);
  assert.throws(() => parseDocumentSources(`${WIKI}\nhttps://fixture.feishu.cn/wiki/node_other`, { wikiResolution: resolution }), /最多选择一个/);
  const direct = Array.from({ length: 10 }, (_, i) => `https://fixture.feishu.cn/docx/doc_${i}`);
  assert.equal(Object.keys(parseDocumentSources(direct.join('\n'))).length, 10);
  assert.throws(() => parseDocumentSources([...direct, WIKI].join('\n'), { wikiResolution: resolution }), /最多选择 10/);
  assert.equal(Object.keys(parseDocumentSources([...direct.slice(0, 9), WIKI].join('\n'), { wikiResolution: resolution })).length, 10);
});

test('only official HTTPS docx/wiki links are normalized and accepted', () => {
  assert.deepEqual(parseDocumentSources(DOCX + '?share=fixture#position\n' + DOCX), { doc_direct: DOCX });
  assert.throws(() => parseDocumentSources('doc_direct'));
  for (const link of ['http://fixture.feishu.cn/docx/doc_direct', 'https://feishu.cn.evil.invalid/wiki/node_fixture', 'https://user:secret@fixture.feishu.cn/wiki/node_fixture', 'https://fixture.feishu.cn:8443/wiki/node_fixture', 'https://fixture.feishu.cn/wiki/node_fixture/extra', 'https://fixture.feishu.cn/drive/node_fixture']) {
    assert.throws(() => parseDocumentLinks(link));
  }
  assert.equal(parseDocumentLinks('https://feishu.cn/wiki/node_fixture?share=fixture').wikiSourceUrl, 'https://feishu.cn/wiki/node_fixture');
});

test('node, source, document token and result type must match the explicit request', async () => {
  const context = { open: true, accountAlias: 'account_fixture', chatId: 'oc_fixture', links: WIKI };
  for (const patch of [{ nodeToken: 'node_other' }, { sourceUrl: 'https://other.feishu.cn/wiki/node_fixture' }, { sourceType: 'docx' }, { documentId: '../node_fixture' }, { title: null }]) {
    const resolver = createWikiSourceResolver(() => context);
    await assert.rejects(resolver.resolve(async () => ({ ...resolution, ...patch })), /解析结果.*不一致/);
  }
});
