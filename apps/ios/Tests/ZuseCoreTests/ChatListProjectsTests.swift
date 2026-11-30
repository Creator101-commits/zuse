import Foundation
import Testing

@testable import ZuseCore

@Test func repositorySpellingsReduceToOneKey() {
  for spelling in [
    "https://github.com/opcodehq/zuse.git", "HTTPS://GitHub.com/OpcodeHQ/Zuse.GIT",
    "git@github.com:opcodehq/zuse.git", "ssh://git@github.com/opcodehq/zuse",
    "github.com/opcodehq/zuse", "github.com/opcodehq/zuse/", "https://github.com:443/opcodehq/zuse",
  ] {
    #expect(RepositorySpelling.key(spelling) == "github.com/opcodehq/zuse", "\(spelling)")
  }
  // Local-only identities and bare names are not repository locations.
  for spelling in ["commit:4f2a9c", "local:ab12cd", "zuse", "", "localhost/owner/repo"] {
    #expect(RepositorySpelling.key(spelling) == nil, "\(spelling)")
  }
  #expect(RepositorySpelling.key("gitlab.example.com/group/sub/repo") != nil)
}

@Test func ownerAndNameKeepTheirCase() {
  #expect(RepositorySpelling.ownerAndName("github.com/SwarajBachu/Zuse") == "SwarajBachu/Zuse")
  #expect(RepositorySpelling.ownerAndName("git@github.com:opcodehq/zuse.git") == "opcodehq/zuse")
  #expect(RepositorySpelling.ownerAndName("commit:4f2a9c") == nil)
}

@Test func githubOwnersGiveProfilePictures() {
  #expect(RepositorySpelling.githubOwner("github.com/swarajbachu/zuse") == "swarajbachu")
  #expect(RepositorySpelling.githubOwner("git@github.com:opcodehq/zuse.git") == "opcodehq")
  #expect(RepositorySpelling.githubOwner("gitlab.com/acme/web") == nil)
  #expect(RepositorySpelling.githubOwner("commit:4f2a9c") == nil)
  #expect(RepositorySpelling.githubOwner("github.com/.hidden/repo") == nil)
  #expect(
    RepositorySpelling.avatarURL("github.com/opcodehq/zuse")?.absoluteString
      == "https://github.com/opcodehq.png?size=80")
  #expect(RepositorySpelling.avatarURL(nil) == nil)
  #expect(RepositorySpelling.shortName("acme/web") == "web")
  #expect(RepositorySpelling.shortName("web/") == "web")
  #expect(RepositorySpelling.shortName("  ") == nil)
}

@Test func repeatedNamesReadAsOwnerAndRepository() {
  let labels = ChatList.projectLabels([
    ProjectLabelInput(name: "zuse", repository: "github.com/swarajbachu/zuse"),
    ProjectLabelInput(name: "Zuse", repository: "git@github.com:opcodehq/zuse.git"),
    ProjectLabelInput(name: "website", repository: "github.com/acme/website"),
    // The same repository under one name never collides with itself.
    ProjectLabelInput(name: "docs", repository: "github.com/acme/docs"),
    ProjectLabelInput(name: "docs", repository: "https://github.com/acme/docs.git"),
    // Without a repository there is nothing better to show.
    ProjectLabelInput(name: "scripts", repository: nil),
    ProjectLabelInput(name: "scripts", repository: "github.com/acme/scripts"),
  ])
  #expect(
    labels == [
      "swarajbachu/zuse", "opcodehq/zuse", "website", "docs", "docs", "scripts", "acme/scripts",
    ])
}

private func session(_ id: String, project: String, title: String? = nil) -> SessionRow {
  SessionRow(
    id: id, projectId: project, title: title ?? id, providerId: "codex", model: "m",
    worktreeId: nil)
}

private func cloud(
  _ id: String, project: String, repository: String, identity: String?, state: String = "ready",
  desired: String = "ready", runtime: String = "online"
) -> CloudChat {
  var chat = CloudChat(
    workspaceId: "ws-" + id, projectId: project, chatId: id, initialSessionId: "s-" + id,
    activeSessionId: nil, title: id, repositoryDisplayName: repository, state: state,
    desiredState: desired, runtimeState: runtime)
  chat.repositoryIdentity = identity
  return chat
}

@Test func archivedChatsShowOnlyInTheArchivedView() {
  let web = "github.com/a/web"
  let projects = [
    ProjectRow(id: "web", name: "web", remoteRepository: web),
    ProjectRow(id: "old", name: "old"),
  ]
  let rows = ChatList.homeRows(
    computerLabel: "Studio", projects: projects,
    sessions: (0..<7).map { session("live-\($0)", project: "web") },
    archivedSessions: [
      session("gone-local", project: "web"), session("only-archived", project: "old"),
    ],
    includesComputerChats: true,
    cloudChats: [
      cloud("live-cloud", project: "p1", repository: "a/web", identity: web),
      cloud(
        "gone-cloud", project: "p1", repository: "a/web", identity: web, state: "archived",
        desired: "archived", runtime: "offline"),
    ])
  // "All chats" (every project) and a single project leave archived chats out entirely.
  for sections in [
    ChatList.sections(rows, archive: .active), ChatList.sections(rows, project: "web"),
  ] {
    #expect(sections.map(\.title) == ["web"], "A project with only archived chats has no section")
    let shown = sections.flatMap(\.rows)
    #expect(shown.allSatisfy { !$0.archived })
    #expect(shown.count == 8 && shown.contains { $0.chatID == "live-cloud" })
    // "Show N more" counts only the chats that show.
    #expect(sections[0].page().hiddenCount == 8 - ChatList.previewCount)
  }
  // The Archived view shows only archived chats, local and cloud, in their projects.
  let archived = ChatList.sections(rows, archive: .archived)
  #expect(archived.map(\.title) == ["web", "old"])
  #expect(
    archived.map { Set($0.rows.map(\.chatID)) } == [
      ["gone-local", "gone-cloud"], ["only-archived"],
    ]
  )
  // The project menu offers only projects with chats to show.
  #expect(ChatList.projectNames(rows.filter { !$0.archived }) == ["web"])
}

@Test func cloudChatsJoinTheComputerProjectOnTheirRepository() {
  let projects = [
    ProjectRow(
      id: "space-zuse", name: "zuse", repositoryId: "commit:abc",
      remoteRepository: "github.com/SwarajBachu/zuse"),
    ProjectRow(
      id: "space-site", name: "website", repositoryId: "github.com/acme/website",
      remoteRepository: nil),
    ProjectRow(id: CanonicalWorkspace.projectless, name: "Chats without a project"),
  ]
  let rows = ChatList.homeRows(
    computerLabel: "Studio", projects: projects,
    sessions: [
      session("local", project: "space-zuse"), session("loose", project: "__projectless__"),
    ],
    includesComputerChats: true,
    cloudChats: [
      // Matched by the checkout's origin remote, whatever its spelling and case.
      cloud(
        "c1", project: "p1", repository: "swarajbachu/zuse", identity: "github.com/swarajbachu/zuse"
      ),
      // Matched by an identity that is itself a remote.
      cloud("c2", project: "p2", repository: "acme/website", identity: "github.com/acme/website"),
      // Same short name as a computer project, different repository: its own section.
      cloud("c3", project: "p3", repository: "opcodehq/zuse", identity: "github.com/opcodehq/zuse"),
      cloud("c4", project: "p4", repository: "acme/api", identity: "github.com/acme/api"),
    ])
  let sections = ChatList.sections(rows)
  #expect(
    sections.map(\.title) == ["SwarajBachu/zuse", "No project", "website", "opcodehq/zuse", "api"])
  #expect(sections[0].id == "computer|space-zuse")
  #expect(sections[0].rows.map(\.chatID) == ["local", "c1"])
  #expect(sections[0].localProjectID == "space-zuse" && !sections[0].isCloud)
  #expect(sections[0].hasCloudChats)
  #expect(sections[0].avatarURL?.absoluteString == "https://github.com/SwarajBachu.png?size=80")
  // A computer project with only cloud chats listed is still the computer's project.
  #expect(sections[2].id == "computer|space-site" && sections[2].localProjectID == "space-site")
  #expect(!sections[2].isCloud)
  #expect(sections[1].localProjectID == CanonicalWorkspace.projectless)
  #expect(sections[1].avatarURL == nil)
  #expect(sections[3].isCloud && sections[3].id == "cloud|github.com/opcodehq/zuse")
  #expect(sections[3].avatarURL?.absoluteString == "https://github.com/opcodehq.png?size=80")
  #expect(sections[4].isCloud && sections[4].localProjectID == nil)
  // The project filter and its menu use the same names.
  #expect(ChatList.sections(rows, project: "opcodehq/zuse").flatMap(\.rows).map(\.chatID) == ["c3"])
  #expect(ChatList.projectNames(rows).contains("SwarajBachu/zuse"))
  // A computer that is connecting still files cloud chats under its projects.
  let cloudOnly = ChatList.homeRows(
    computerLabel: "Studio", projects: projects, includesComputerChats: false,
    cloudChats: [
      cloud("c1", project: "p1", repository: "x/zuse", identity: "github.com/swarajbachu/zuse")
    ])
  #expect(ChatList.sections(cloudOnly).map(\.id) == ["computer|space-zuse"])
}

@Test func clonesAndWorktreesOfOneRepositoryAreOneProject() {
  let projects = [
    ProjectRow(
      id: "main", name: "zuse", repositoryId: "commit:abc",
      remoteRepository: "github.com/opcodehq/zuse"),
    ProjectRow(id: "tree", name: "zuse-fix", repositoryId: "commit:abc", remoteRepository: nil),
    ProjectRow(id: "notes", name: "notes"),
  ]
  let rows = ChatList.homeRows(
    computerLabel: "Studio", projects: projects,
    sessions: [
      session("a", project: "tree"), session("b", project: "main"), session("c", project: "notes"),
    ],
    includesComputerChats: true, cloudChats: [])
  let sections = ChatList.sections(rows)
  #expect(sections.map(\.title) == ["zuse", "notes"])
  #expect(sections[0].id == "computer|main" && sections[0].rows.map(\.chatID) == ["a", "b"])
  #expect(sections[1].repository == nil && sections[1].avatarURL == nil)
}

@Test func cloudChatsWithoutARepositoryIdentityStayApart() {
  // The cloud projects list didn't load: no identity, so never matched by name alone.
  let rows = ChatList.homeRows(
    computerLabel: "Studio", projects: [ProjectRow(id: "s", name: "web")],
    sessions: [session("local", project: "s")], includesComputerChats: true,
    cloudChats: [
      cloud("c1", project: "p", repository: "acme/web", identity: nil),
      cloud("c2", project: "q", repository: CloudChat.unknownRepository, identity: nil),
    ])
  let sections = ChatList.sections(rows)
  #expect(sections.map(\.title) == ["web", "web", "Cloud"])
  #expect(sections.map(\.isCloud) == [false, true, true])
}

@Test func cloudMarksAndOnlineState() {
  #expect(cloud("a", project: "p", repository: "r", identity: nil).isOnline)
  #expect(!cloud("a", project: "p", repository: "r", identity: nil, runtime: "offline").isOnline)
  #expect(!cloud("a", project: "p", repository: "r", identity: nil, state: "paused").isOnline)
  let row = ChatList.row(
    cloud: cloud("a", project: "p", repository: "r", identity: "github.com/a/r"))
  #expect(row.online && row.repository == "github.com/a/r")
  let all = DitherMonitor.solid + DitherMonitor.faint
  #expect(all.allSatisfy { $0.x >= 0 && $0.y >= 0 && $0.x + $0.width <= DitherCloud.gridSize })
  var covered = Set<[Int]>()
  for cell in all {
    for x in cell.x..<(cell.x + cell.width) { #expect(covered.insert([x, cell.y]).inserted) }
  }
}

@Test func spacesDecodeTheirRepository() {
  let space: JSONValue = .object([
    "id": .string("s"), "path": .string("/Users/me/code/zuse"), "name": .string("  "),
    "repositoryId": .string("commit:abc"), "remoteRepository": .string("github.com/opcodehq/zuse"),
  ])
  let project = CanonicalWorkspace.project(space: space, id: "s")
  #expect(project.name == "zuse")
  #expect(project.repositoryId == "commit:abc")
  #expect(project.remoteRepository == "github.com/opcodehq/zuse")
  let plain = CanonicalWorkspace.project(
    space: .object(["path": .string("/tmp/notes"), "name": .string("Notes")]), id: "n")
  #expect(plain.name == "Notes" && plain.repositoryId == nil && plain.remoteRepository == nil)
  // Rows cached before these fields existed still decode.
  let cached = try? JSONDecoder().decode(
    ProjectRow.self, from: Data(#"{"id":"s","name":"zuse"}"#.utf8))
  #expect(cached?.remoteRepository == nil && cached?.name == "zuse")
}

@Test func cloudChatsCarryTheirProjectsRepository() throws {
  let rows: [JSONValue] = [
    .object([
      "workspaceId": .string("w"), "projectId": .string("proj_web"), "chatId": .string("c"),
      "initialSessionId": .string("s"), "state": .string("ready"),
    ])
  ]
  let projects = try JSONValue.array([
    .object([
      "projectId": .string("proj_web"), "displayName": .string("acme/web"),
      "repositoryIdentity": .string("github.com/acme/web"),
    ])
  ]).decode([CloudProject].self)
  let chat = try #require(try CloudClient.chats(rows, projects: projects).first)
  #expect(chat.repositoryIdentity == "github.com/acme/web")
  #expect(try CloudClient.chats(rows, projects: nil).first?.repositoryIdentity == nil)
}
