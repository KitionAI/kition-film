# Changelog

## Unreleased

- One export command: `file.export {format, path?, …}` writes every format the kit exports (mp4,
  mov, mxf, png, tif, bmp, gif, wav, aif, edl, xml, fcpxml, otio, aaf, omf, ale) and refuses a
  parameter of another format. It replaces `file.exportMedia`, `file.exportInterchange`,
  `file.exportEdl`, `file.exportFcp7Xml`, `file.exportFcpxml`, `file.exportOtio`,
  `file.exportAaf`, `file.exportOmf` and `file.exportAle`; AAF and OMF's `audio` is `audioMedia`,
  the log's `items` is `ids`, and a movie's encoder is `codec`. `kit.json` `exports` lists the
  sixteen formats.

## 0.1.0

The first public version of Kition Film.
