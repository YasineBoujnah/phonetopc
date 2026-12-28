import 'dart:io';

import 'package:flutter/services.dart';

class FileOpenerService {
  FileOpenerService({MethodChannel? channel})
      : _channel = channel ?? const MethodChannel('com.lanlink.lanlink/files');

  final MethodChannel _channel;

  /// Copies a verified local file into Android's public `Downloads/LANLink`
  /// folder (via MediaStore on Android 10+) and returns the saved `content://`
  /// URI or absolute file path.
  Future<String> saveToPublicDownloads({
    required String sourcePath,
    required String fileName,
    String? mimeType,
  }) async {
    if (!Platform.isAndroid) {
      return sourcePath;
    }
    final saved = await _channel.invokeMethod<String>(
      'saveToPublicDownloads',
      {
        'sourcePath': sourcePath,
        'fileName': fileName,
        'mimeType': mimeType,
      },
    );
    if (saved == null || saved.isEmpty) {
      throw StateError('Failed to save $fileName to public Downloads');
    }
    return saved;
  }

  /// Opens a saved file path or `content://` URI with the default system app.
  Future<void> openFile({
    required String pathOrUri,
    String? mimeType,
  }) async {
    if (!Platform.isAndroid) {
      return;
    }
    await _channel.invokeMethod<bool>(
      'openFile',
      {
        'pathOrUri': pathOrUri,
        'mimeType': mimeType,
      },
    );
  }
}
