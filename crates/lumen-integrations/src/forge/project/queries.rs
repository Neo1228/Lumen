//! GraphQL query texts.

pub(super) const FIELD_FRAGMENT: &str = r#"
fragment FieldConfig on ProjectV2FieldConfiguration {
  __typename
  ... on ProjectV2Field { id name dataType }
  ... on ProjectV2SingleSelectField { id name dataType options { id name color } }
  ... on ProjectV2IterationField {
    id name dataType
    configuration {
      iterations { id title startDate duration }
      completedIterations { id title startDate duration }
    }
  }
}
"#;

pub(super) const VIEWER_PROJECTS_QUERY: &str = r#"
query {
  viewer {
    login
    url
    projectsV2(first: 40) {
      nodes {
        id number title url
        owner { __typename ... on Organization { login } ... on User { login } }
      }
    }
  }
}
"#;

pub(super) const ORG_PROJECTS_QUERY: &str = r#"
query {
  viewer {
    organizations(first: 20) {
      nodes {
        login
        projectsV2(first: 20) {
          nodes { id number title url }
        }
      }
    }
  }
}
"#;

pub(super) const VIEWS_QUERY: &str = r#"
query($owner:String!, $num:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) {
      id title url
      views(first: 20) {
        nodes { id number name layout }
      }
    }
  }
}
"#;

pub(super) const CONFIG_QUERY: &str = r#"
query($owner:String!, $num:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) {
      id title url
      views(first: 20) {
        nodes {
          id number name layout filter
          fields(first: 50) { nodes { ...FieldConfig } }
          groupByFields(first: 10) { nodes { ...FieldConfig } }
          __VERTICAL__
          sortByFields(first: 10) { nodes { direction field { ...FieldConfig } } }
        }
      }
    }
  }
}
__FRAGMENT__
"#;

pub(super) const VERTICAL_SELECTION: &str =
    "verticalGroupByFields(first: 10) { nodes { ...FieldConfig } }";

pub(super) const ITEMS_QUERY: &str = r#"
query(__AFTER_VAR__$owner:String!, $num:Int!, $q:String!, $first:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) {
      items(first:$first__AFTER_ARG__, query:$q, orderBy:{field: POSITION, direction: ASC}) {
        totalCount
        pageInfo { hasNextPage endCursor }
        nodes {
          id type updatedAt
          content {
            __typename
            ... on Issue {
              number title url state
              repository { nameWithOwner }
              assignees(first: 5) { nodes { login } }
              labels(first: 10) { nodes { name } }
            }
            ... on PullRequest {
              number title url state isDraft
              repository { nameWithOwner }
              assignees(first: 5) { nodes { login } }
              labels(first: 10) { nodes { name } }
            }
            ... on DraftIssue { id title body }
          }
          fieldValues(first: 100) {
            nodes {
              __typename
              ... on ProjectV2ItemFieldSingleSelectValue { field { ...FieldConfig } name color optionId }
              ... on ProjectV2ItemFieldIterationValue { field { ...FieldConfig } title startDate duration iterationId }
              ... on ProjectV2ItemFieldTextValue { field { ...FieldConfig } text }
              ... on ProjectV2ItemFieldNumberValue { field { ...FieldConfig } number }
              ... on ProjectV2ItemFieldDateValue { field { ...FieldConfig } date }
              ... on ProjectV2ItemFieldLabelValue { field { ...FieldConfig } labels(first: 10) { nodes { name color } } }
              ... on ProjectV2ItemFieldUserValue { field { ...FieldConfig } users(first: 5) { nodes { login name avatarUrl } } }
            }
          }
        }
      }
    }
  }
}
__FRAGMENT__
"#;

pub(super) const REF_QUERY: &str = r#"
query($owner:String!, $num:Int!) {
  __ROOT__(login:$owner) {
    projectV2(number:$num) { id title url }
  }
}
"#;
