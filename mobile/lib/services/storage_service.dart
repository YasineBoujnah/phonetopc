import 'dart:convert';

import 'package:path/path.dart' as p;
import 'package:shared_preferences/shared_preferences.dart';
import 'package:sqflite/sqflite.dart';
import 'package:uuid/uuid.dart';

import '../models/device.dart';
import '../models/message_item.dart';
import '../models/protocol.dart';

class StorageService {
  StorageService._(this._prefs, this._db);

  static const _deviceIdKey = 'lanlink_device_id';
  static const _deviceNameKey = 'lanlink_device_name';
  static const _pairedDesktopKey = 'lanlink_paired_desktop';

  final SharedPreferences _prefs;
  final Database? _db;

  static Future<StorageService> open({bool enableSqlite = true}) async {
    final prefs = await SharedPreferences.getInstance();
    Database? db;
    if (enableSqlite) {
      final dbPath = p.join(await getDatabasesPath(), 'lanlink_mobile.db');
      db = await openDatabase(
        dbPath,
        version: 1,
        onCreate: (database, version) async {
          await database.execute('''
            CREATE TABLE messages (
              id TEXT PRIMARY KEY,
              sender_device_id TEXT NOT NULL,
              sender_name TEXT NOT NULL,
              kind TEXT NOT NULL,
              body TEXT NOT NULL,
              created_at_ms INTEGER NOT NULL
            )
          ''');
        },
      );
    }
    return StorageService._(prefs, db);
  }

  String getOrCreateDeviceId() {
    final existing = _prefs.getString(_deviceIdKey);
    if (existing != null && existing.isNotEmpty) return existing;
    final generated = 'android-${const Uuid().v4()}';
    _prefs.setString(_deviceIdKey, generated);
    return generated;
  }

  String getDeviceName() {
    return _prefs.getString(_deviceNameKey) ?? 'Android Phone';
  }

  Future<void> setDeviceName(String name) async {
    await _prefs.setString(_deviceNameKey, name.trim());
  }

  PairedDesktop? loadPairedDesktop() {
    final raw = _prefs.getString(_pairedDesktopKey);
    if (raw == null || raw.isEmpty) return null;
    try {
      return PairedDesktop.fromJson(jsonDecode(raw) as Map<String, dynamic>);
    } catch (_) {
      return null;
    }
  }

  Future<void> savePairedDesktop(PairedDesktop desktop) async {
    await _prefs.setString(_pairedDesktopKey, jsonEncode(desktop.toJson()));
  }

  Future<void> clearPairedDesktop() async {
    await _prefs.remove(_pairedDesktopKey);
  }

  Future<void> saveMessage(MessageItem item) async {
    final db = _db;
    if (db == null) return;
    await db.insert(
      'messages',
      {
        'id': item.id,
        'sender_device_id': item.senderDeviceId,
        'sender_name': item.senderName,
        'kind': item.kind.toWire(),
        'body': item.body,
        'created_at_ms': item.createdAtMs,
      },
      conflictAlgorithm: ConflictAlgorithm.replace,
    );
  }

  Future<List<MessageItem>> loadMessages() async {
    final db = _db;
    if (db == null) return const [];
    final rows = await db.query('messages', orderBy: 'created_at_ms ASC');
    return rows
        .map(
          (r) => MessageItem(
            id: r['id'] as String,
            senderDeviceId: r['sender_device_id'] as String,
            senderName: r['sender_name'] as String,
            kind: MessageKind.fromWire(r['kind'] as String?),
            body: r['body'] as String,
            createdAtMs: r['created_at_ms'] as int,
          ),
        )
        .toList();
  }
}
