import Foundation
import Testing

@testable import ZuseCore

#if canImport(FoundationNetworking)
  import FoundationNetworking
#endif

private final class RequestProbe: @unchecked Sendable {
  let lock = NSLock()
  private var requests: [URLRequest] = []
  func record(_ request: URLRequest) {
    lock.lock()
    defer { lock.unlock() }
    requests.append(request)
  }
  func snapshot() -> [URLRequest] {
    lock.lock()
    defer { lock.unlock() }
    return requests
  }
}
private final class MockHTTP: URLProtocol, @unchecked Sendable {
  private final class Handlers: @unchecked Sendable {
    let lock = NSLock()
    var values: [String: @Sendable (URLRequest) -> (Int, JSONValue)] = [:]
    func set(_ host: String, _ value: (@Sendable (URLRequest) -> (Int, JSONValue))?) {
      lock.lock()
      defer { lock.unlock() }
      values[host] = value
    }
    func get(_ host: String) -> (@Sendable (URLRequest) -> (Int, JSONValue))? {
      lock.lock()
      defer { lock.unlock() }
      return values[host]
    }
  }
  private static let handlers = Handlers()
  static func configure(_ host: String, handler: (@Sendable (URLRequest) -> (Int, JSONValue))?) {
    handlers.set(host, handler)
  }
  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
  override func startLoading() {
    guard let url = request.url, let host = url.host, let handler = Self.handlers.get(host) else {
      client?.urlProtocol(self, didFailWithError: ClientError("No fixture handler"))
      return
    }
    let (status, value) = handler(request)
    let response = HTTPURLResponse(
      url: url, statusCode: status, httpVersion: "HTTP/1.1",
      headerFields: ["Content-Type": "application/json"])!
    client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
    client?.urlProtocol(self, didLoad: (try? JSONEncoder().encode(value)) ?? Data())
    client?.urlProtocolDidFinishLoading(self)
  }
  override func stopLoading() {}
}
private func fixture(
  organization: String? = nil, _ handler: @escaping @Sendable (URLRequest) -> (Int, JSONValue)
) -> (CloudClient, URLSession, String) {
  let host = UUID().uuidString.lowercased() + ".test"
  MockHTTP.configure(host, handler: handler)
  let configuration = URLSessionConfiguration.ephemeral
  configuration.protocolClasses = [MockHTTP.self]
  let session = URLSession(configuration: configuration)
  return (
    CloudClient(
      baseURL: URL(string: "https://" + host)!, organizationID: organization, session: session
    ) { "access-token" },
    session, host
  )
}
private func body(_ request: URLRequest) throws -> JSONValue {
  var bytes = request.httpBody
  if bytes == nil, let stream = request.httpBodyStream {
    stream.open()
    defer { stream.close() }
    var data = Data()
    var buffer = [UInt8](repeating: 0, count: 4096)
    while true {
      let count = stream.read(&buffer, maxLength: buffer.count)
      if count <= 0 { break }
      data.append(contentsOf: buffer.prefix(count))
    }
    bytes = data
  }
  return try JSONDecoder().decode(JSONValue.self, from: #require(bytes))
}

@Test func cloudProofBindsTheDeviceAuthorizationToken() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (200, .object([:]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  let proof = try DeviceProof(rawKey: DeviceProof.generateKey())
  _ = try await client.request(
    "/v1/environments/host/connect", method: "POST", proof: proof, deviceToken: "device-access")
  let request = try #require(probe.snapshot().first)
  #expect(request.value(forHTTPHeaderField: "Authorization") == "DPoP device-access")
  let actual = try #require(request.value(forHTTPHeaderField: "DPoP"))
  let expected = try proof.sign(method: "POST", url: request.url!, accessToken: "device-access")
  func claims(_ jwt: String) throws -> JSONValue {
    var encoded = String(jwt.split(separator: ".")[1]).replacingOccurrences(of: "-", with: "+")
      .replacingOccurrences(of: "_", with: "/")
    encoded += String(repeating: "=", count: (4 - encoded.count % 4) % 4)
    return try JSONDecoder().decode(JSONValue.self, from: #require(Data(base64Encoded: encoded)))
  }
  #expect(try claims(actual)["ath"] == claims(expected)["ath"])
  #expect(try claims(actual)["ath"].string != nil)
}

@Test func cloudConnectionWakesPausedWorkspaceWithoutReplacingIt() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (
      200,
      request.httpMethod == "POST"
        ? .object(["workspaceId": .string("workspace/one")]) : .object(["state": .string("paused")])
    )
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  try await client.prepareConnection(workspaceID: "workspace/one")
  let requests = probe.snapshot()
  #expect(requests.count == 2)
  #expect(requests[0].httpMethod == "GET")
  #expect(requests[1].url?.absoluteString.contains("workspace%2Fone/resume") == true)
  #expect(requests[1].httpMethod == "POST")
  #expect(
    requests.allSatisfy { $0.value(forHTTPHeaderField: "Authorization") == "Bearer access-token" })
}

@Test func cloudReadDoesNotResumeAnAlreadyReadyWorkspace() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (200, .object(["state": .string("ready")]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  try await client.prepareConnection(workspaceID: "workspace")
  #expect(probe.snapshot().count == 1)
}

@Test func cloudAccessErrorsPreserveActionableDisposition() async throws {
  let (client, session, host) = fixture { _ in
    (403, .object(["error": .string("cloud_entitlement_required")]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  do {
    _ = try await client.request("/v1/cloud/projects")
    Issue.record("Expected access failure")
  } catch let error as ClientError {
    #expect(error.requiresUserAction)
    #expect(error.message == "Cloud entitlement required")
  }
}

@Test func cloudCredentialsCannotBeSentToAnotherOrigin() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (200, .null)
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  await #expect(throws: ClientError.self) {
    _ = try await client.request("https://other.test/v1/cloud/projects")
  }
  await #expect(throws: ClientError.self) {
    _ = try await client.request("http://" + host + "/v1/cloud/projects")
  }
  #expect(probe.snapshot().isEmpty)
}

@Test func reconnectDoesNotUndoAPausedWorkspace() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (200, .object(["state": .string("paused"), "desiredState": .string("paused")]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  do {
    try await client.prepareConnection(workspaceID: "workspace", wakeIfPaused: false)
    Issue.record("Automatic reconnection must respect pause")
  } catch let error as ClientError {
    #expect(error.code == "workspace-paused")
    #expect(error.requiresUserAction)
  }
  #expect(probe.snapshot().map(\.httpMethod) == ["GET"])
}

@Test func reconnectWaitsForAnAlreadyRequestedWakeWithoutSubmittingAnother() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (200, .object(["state": .string("paused"), "desiredState": .string("ready")]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  try await client.prepareConnection(workspaceID: "workspace", wakeIfPaused: false)
  #expect(probe.snapshot().count == 1)
}

@Test func cloudLifecycleRequestsKeepTheirOriginalIdentityAndResource() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (200, .object(["workspaceId": .string("workspace/one")]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  for action in CloudWorkspaceAction.allCases {
    _ = try await client.control(
      workspaceID: "workspace/one", action: action, commandID: "original-" + action.rawValue)
  }
  let requests = probe.snapshot()
  #expect(requests.count == 4)
  for (request, action) in zip(requests, CloudWorkspaceAction.allCases) {
    #expect(request.httpMethod == "POST")
    #expect(request.url?.absoluteString.contains("workspace%2Fone/" + action.rawValue) == true)
    var bytes = request.httpBody
    if bytes == nil, let stream = request.httpBodyStream {
      stream.open()
      defer { stream.close() }
      var buffer = [UInt8](repeating: 0, count: 4096)
      let count = stream.read(&buffer, maxLength: buffer.count)
      if count > 0 { bytes = Data(buffer.prefix(count)) }
    }
    let body = try JSONDecoder().decode(JSONValue.self, from: #require(bytes))
    #expect(body["workspaceId"].string == "workspace/one")
    #expect(body["commandId"].string == "original-" + action.rawValue)
  }
}

@Test func archivedCatalogCanBeRequestedExplicitly() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (200, .object(["workspaces": .array([])]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  _ = try await client.chats(scope: .all)
  // The projects list is fetched alongside, to name each chat's repository.
  #expect(
    Set(probe.snapshot().compactMap(\.url?.path)) == ["/v1/cloud/workspaces", "/v1/cloud/projects"])
}

@Test func cloudChatsNameTheirRepositoryFromTheProjectsList() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    if request.url?.path == "/v1/cloud/projects" {
      return (
        200,
        .object([
          "projects": .array([
            .object(["projectId": .string("project_3d6b"), "displayName": .string("acme/web")])
          ])
        ])
      )
    }
    let rows: [JSONValue] = [
      .object([
        "workspaceId": .string("w1"), "projectId": .string("project_3d6b"),
        "chatId": .string("c1"), "initialSessionId": .string("s1"), "state": .string("paused"),
        "branch": .string("fix-login"), "lastActivityAt": .number(1_700_000_000_000),
      ]),
      // A project the list doesn't know, and an older server's date string.
      .object([
        "workspaceId": .string("w2"), "projectId": .string("project_9a1f"),
        "chatId": .string("c2"), "initialSessionId": .string("s2"), "state": .string("ready"),
        "branch": .string(""), "lastActivityAt": .string("2026-11-01T00:00:00Z"),
      ]),
    ]
    return (200, .object(["workspaces": .array(rows)]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  let chats = try await client.chats()
  #expect(chats.map(\.repositoryDisplayName) == ["acme/web", CloudChat.unknownRepository])
  #expect(chats.map(\.branch) == ["fix-login", nil])
  #expect(chats.map(\.lastActivityAt) == [1_700_000_000_000, nil])
  #expect(chats.first?.lastActivity == Date(timeIntervalSince1970: 1_700_000_000))
  #expect(
    chats.first?.summary(now: Date(timeIntervalSince1970: 1_700_007_200))
      == "acme/web · fix-login · Paused · 2h")
}

@Test func cloudChatsStayReadableWhenTheProjectsListFails() async throws {
  let (client, session, host) = fixture { request in
    if request.url?.path == "/v1/cloud/projects" {
      return (500, .object(["error": .string("internal")]))
    }
    let row: JSONValue = .object([
      "workspaceId": .string("w1"),
      "projectId": .string("project_3d6bff4de5a34ef5b345c71dd9686801"),
      "chatId": .string("c1"), "initialSessionId": .string("s1"), "state": .string("ready"),
    ])
    return (200, .object(["workspaces": .array([row])]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  let chats = try await client.chats()
  #expect(chats.map(\.repositoryDisplayName) == ["Cloud"])
  #expect(chats.first?.summary().contains("project_") == false)
}

@Test func cloudRowsPreferTheirOwnRepositoryNameOverTheProjectsList() throws {
  let projects = try JSONValue.array([
    .object(["projectId": .string("p1"), "displayName": .string("acme/listed")]),
    // No display name or identity: the decoder falls back to the id, which is never shown.
    .object(["projectId": .string("p2")]),
  ]).decode([CloudProject].self)
  func row(_ id: String, project: String, name: String? = nil) -> JSONValue {
    .object([
      "workspaceId": .string(id), "projectId": .string(project), "chatId": .string(id),
      "initialSessionId": .string(id), "state": .string("ready"),
      "repositoryDisplayName": name.map(JSONValue.string) ?? .null,
    ])
  }
  let chats = try CloudClient.chats(
    [
      row("a", project: "p1", name: "acme/own"), row("b", project: "p1"),
      row("c", project: "p2"), row("d", project: "p1", name: "p1"),
    ], projects: projects)
  #expect(
    chats.map(\.repositoryDisplayName) == ["acme/own", "acme/listed", "Cloud", "acme/listed"])
}

@Test func cachedChatsNamedByProjectIdReadAsCloud() throws {
  // Older versions cached the project id as the repository name.
  let chat = try JSONValue.object([
    "workspaceId": .string("w"), "projectId": .string("project_3d6b"), "chatId": .string("c"),
    "initialSessionId": .string("s"), "title": .string("Chat"),
    "repositoryDisplayName": .string("project_3d6b"), "state": .string("paused"),
    "desiredState": .string("paused"), "runtimeState": .string("offline"),
  ]).decode(CloudChat.self)
  #expect(chat.repositoryName == "Cloud")
  #expect(chat.branch == nil && chat.lastActivity == nil)
  #expect(chat.summary() == "Cloud · Paused")
}

@Test func rustWorkspaceCatalogSeparatesActiveAndArchivedChats() async throws {
  let (client, session, host) = fixture { _ in
    let rows: [JSONValue] = ["ready", "archived", "deleted"].map { state in
      .object([
        "workspaceId": .string(state), "projectId": .string("project"), "chatId": .string("thread"),
        "initialSessionId": .string("session"), "state": .string(state),
      ])
    }
    return (200, .object(["workspaces": .array(rows)]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  #expect(try await client.chats().map(\.workspaceId) == ["ready"])
  #expect(try await client.chats(scope: .archived).map(\.workspaceId) == ["archived"])
  #expect(try await client.chats(scope: .all).map(\.workspaceId) == ["ready", "archived"])
  #expect(try await client.chats().first?.sessionID == "session")
}

@Test func lifecyclePresentationDistinguishesProgressAndAvailableActions() throws {
  func chat(_ state: String, desired: String?) throws -> CloudChat {
    try JSONValue.object([
      "workspaceId": .string("w"), "projectId": .string("p"), "chatId": .string("c"),
      "initialSessionId": .string("s"), "title": .string("Chat"),
      "repositoryDisplayName": .string("Repo"),
      "state": .string(state), "desiredState": desired.map(JSONValue.string) ?? .null,
      "runtimeState": .string("offline"),
    ]).decode(CloudChat.self)
  }
  #expect(try chat("ready", desired: "ready").availableActions == [.pause, .archive])
  #expect(try chat("paused", desired: "paused").availableActions == [.resume, .archive])
  #expect(try chat("archived", desired: "archived").availableActions == [.unarchive])
  let waking = try chat("paused", desired: "ready")
  #expect(
    waking.isTransitioning && waking.statusLabel == "Waking" && waking.availableActions.isEmpty)
  let archiving = try chat("paused", desired: "archived")
  #expect(archiving.isArchived && archiving.isTransitioning && archiving.statusLabel == "Archiving")
}

@Test func cloudActionCannotConfirmADifferentWorkspace() async throws {
  let (client, session, host) = fixture { _ in
    (200, .object(["workspaceId": .string("another-workspace")]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  await #expect(throws: ClientError.self) {
    _ = try await client.control(
      workspaceID: "selected-workspace", action: .pause, commandID: "original-pause")
  }
}

@Test func retiredAccountCredentialsPreventTheRequestFromBeingSent() async throws {
  let probe = RequestProbe()
  let (base, session, host) = fixture { request in
    probe.record(request)
    return (200, .null)
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  let retired = CloudClient(baseURL: base.baseURL, session: session) { throw CancellationError() }
  await #expect(throws: CancellationError.self) {
    _ = try await retired.request(
      "/v1/cloud/agents/configure", method: "POST",
      body: .object(["secret": .string("private-key")]))
  }
  #expect(probe.snapshot().isEmpty)
}

@Test func organizationScopeIsSentOnlyToCloudRoutes() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture(organization: "org_team") { request in
    probe.record(request)
    return (200, .object(["workspaces": .array([]), "environments": .array([])]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  _ = try await client.chats()
  _ = try await client.environments()
  let requests = probe.snapshot()
  func scope(_ path: String) -> String? {
    requests.first { $0.url?.path == path }?.value(forHTTPHeaderField: "x-zuse-workspace")
  }
  #expect(scope("/v1/cloud/workspaces") == "organization:org_team")
  #expect(scope("/v1/cloud/projects") == "organization:org_team")
  // Personal computers refuse an organization scope (`environment_scope_not_supported`).
  #expect(requests.contains { $0.url?.path == "/v1/environments" })
  #expect(scope("/v1/environments") == nil)
  let (personal, personalSession, personalHost) = fixture { request in
    probe.record(request)
    return (200, .object(["workspaces": .array([])]))
  }
  defer {
    personalSession.invalidateAndCancel()
    MockHTTP.configure(personalHost, handler: nil)
  }
  _ = try await personal.chats()
  #expect(probe.snapshot().last?.value(forHTTPHeaderField: "x-zuse-workspace") == nil)
}

private final class Counter: @unchecked Sendable {
  private let lock = NSLock()
  private var value = 0
  func next() -> Int {
    lock.lock()
    defer { lock.unlock() }
    value += 1
    return value - 1
  }
}

@Test func connectionWaitsForTheRuntimeAndStopsOnArchivedOrFailedWorkspaces() async throws {
  let probe = RequestProbe()
  let reads = Counter()
  let (client, session, host) = fixture { request in
    probe.record(request)
    let state = reads.next() < 2 ? "provisioning" : "ready"
    return (200, .object(["workspaceId": .string("w"), "state": .string(state)]))
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  let ready = try await client.waitForRuntime(
    workspaceID: "w", prepared: .object(["state": .string("queued")]), interval: .milliseconds(1))
  #expect(ready["state"].string == "ready")
  #expect(probe.snapshot().count == 3)
  // Runtime ingress being up is enough, as on desktop.
  let early = try await client.waitForRuntime(
    workspaceID: "w",
    prepared: .object(["state": .string("setup"), "runtimeIngressReady": .bool(true)]))
  #expect(early["state"].string == "setup")
  let stopped: [JSONValue] = [
    .object(["state": .string("archived")]),
    .object(["state": .string("ready"), "desiredState": .string("archived")]),
    .object(["state": .string("failed"), "statusCode": .string("environment_setup_failed")]),
  ]
  for prepared in stopped {
    await #expect(throws: ClientError.self) {
      _ = try await client.waitForRuntime(workspaceID: "w", prepared: prepared)
    }
  }
  #expect(probe.snapshot().count == 3)
}

@Test func workspaceCreationSendsTheSavedBodyAndReadsBothIdentities() async throws {
  let probe = RequestProbe()
  let (client, session, host) = fixture { request in
    probe.record(request)
    return (
      200,
      .object([
        "workspace": .object([
          "workspaceId": .string("ws_1"), "chatId": .string("chat_1"),
          "initialSessionId": .string("session_1"),
        ]),
        "chatId": .string("chat_1"), "initialSessionId": .string("session_1"),
        "initialMessageDelivery": .string("server-admitted-v2"),
      ])
    )
  }
  defer {
    session.invalidateAndCancel()
    MockHTTP.configure(host, handler: nil)
  }
  let request = CloudWorkspaceCreateRequest(
    projectId: "proj", providerId: "e2b", baseRef: "refs/heads/main", agent: "claude-code",
    model: "claude-sonnet-5", agentConnectionId: "conn_1", sizeId: "default",
    firstMessage: "Fix the build",
    initialMessageDelivery: CloudWorkspaceCreateRequest.serverAdmitted)
  let created = try await client.createWorkspace(
    body: request.body.setting("idempotencyKey", to: .string("stable-key")))
  #expect(created.workspaceId == "ws_1" && created.initialSessionId == "session_1")
  #expect(created.chatId == "chat_1" && created.initialMessageDelivery == "server-admitted-v2")
  let sent = try body(#require(probe.snapshot().first))
  #expect(sent["idempotencyKey"].string == "stable-key")
  #expect(sent["agentConnectionId"].string == "conn_1")
  #expect(probe.snapshot().first?.url?.path == "/v1/cloud/workspaces")
}
