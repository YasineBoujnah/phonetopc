import 'protocol.dart';

class ServerInfo {
  const ServerInfo({
    required this.protocolVersion,
    required this.deviceId,
    required this.deviceName,
    required this.os,
    required this.port,
    required this.tlsEnabled,
    this.certFingerprintSha256,
    this.transportHints = const [],
  });

  final int protocolVersion;
  final String deviceId;
  final String deviceName;
  final String os;
  final int port;
  final bool tlsEnabled;
  final String? certFingerprintSha256;
  final List<String> transportHints;

  factory ServerInfo.fromJson(Map<String, dynamic> json) {
    return ServerInfo(
      protocolVersion: json['protocol_version'] as int? ?? 1,
      deviceId: json['device_id'] as String? ?? '',
      deviceName: json['device_name'] as String? ?? 'Desktop',
      os: json['os'] as String? ?? 'unknown',
      port: json['port'] as int? ?? defaultPort,
      tlsEnabled: json['tls_enabled'] as bool? ?? false,
      certFingerprintSha256: json['cert_fingerprint_sha256'] as String?,
      transportHints: (json['transport_hints'] as List<dynamic>? ?? [])
          .map((e) => e.toString())
          .toList(),
    );
  }
}

class PairedDesktop {
  const PairedDesktop({
    required this.serverDeviceId,
    required this.serverDeviceName,
    required this.host,
    required this.port,
    required this.token,
    required this.useTls,
    required this.mode,
    this.certFingerprintSha256,
  });

  final String serverDeviceId;
  final String serverDeviceName;
  final String host;
  final int port;
  final String token;
  final bool useTls;
  final TransportMode mode;
  final String? certFingerprintSha256;

  String get baseUrl {
    final scheme = useTls ? 'https' : 'http';
    return '$scheme://$host:$port';
  }

  String get wsUrl {
    final scheme = useTls ? 'wss' : 'ws';
    return '$scheme://$host:$port/ws?token=${Uri.encodeQueryComponent(token)}';
  }

  Map<String, dynamic> toJson() => {
        'server_device_id': serverDeviceId,
        'server_device_name': serverDeviceName,
        'host': host,
        'port': port,
        'token': token,
        'use_tls': useTls,
        'mode': mode.toWire(),
        'cert_fingerprint_sha256': certFingerprintSha256,
      };

  factory PairedDesktop.fromJson(Map<String, dynamic> json) {
    return PairedDesktop(
      serverDeviceId: json['server_device_id'] as String,
      serverDeviceName: json['server_device_name'] as String,
      host: json['host'] as String,
      port: json['port'] as int,
      token: json['token'] as String,
      useTls: json['use_tls'] as bool? ?? false,
      mode: TransportMode.fromWire(json['mode'] as String?),
      certFingerprintSha256: json['cert_fingerprint_sha256'] as String?,
    );
  }
}
