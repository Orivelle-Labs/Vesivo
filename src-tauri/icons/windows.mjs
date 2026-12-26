// An ICO can store a 256px PNG losslessly. Its one directory entry uses
// zero for both 256px dimensions and points just past the 22-byte header.
export function windowsIcon(png) {
  if (png.toString('hex', 0, 8) !== '89504e470d0a1a0a' ||
      png.readUInt32BE(16) !== 256 || png.readUInt32BE(20) !== 256 ||
      png[24] !== 8 || png[25] !== 6) throw Error('Expected a 256px RGBA8 icon');
  const header = Buffer.alloc(22);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(1, 4);
  header.writeUInt16LE(1, 10);
  header.writeUInt16LE(32, 12);
  header.writeUInt32LE(png.length, 14);
  header.writeUInt32LE(header.length, 18);
  return Buffer.concat([header, png]);
}
