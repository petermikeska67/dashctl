//! Verified GraphQL query & mutation strings observed in DoorDash's web frontend
//! (documented in `docs/api-research.md`, adapted from MIT-licensed `ashah360/doordash-mcp`).

pub const AUTOCOMPLETE_FACET_FEED: &str = r#"
query autocompleteFacetFeed($query: String!) {
  autocompleteFacetFeed(query: $query) {
    body {
      id
      body {
        id
        text {
          title
          subtitle
          description
        }
        events {
          click {
            data
          }
        }
      }
    }
  }
}
"#;

pub const STOREPAGE_FEED: &str = r#"
query storepageFeed($storeId: ID!, $isMerchantPreview: Boolean) {
  storepageFeed(storeId: $storeId, isMerchantPreview: $isMerchantPreview) {
    storeHeader {
      id
      name
      description
      isConvenience
      priceRangeDisplayString
      asapMinutes
      ratings {
        averageRating
        numRatingsDisplayString
      }
      address {
        street
        city
        state
        lat
        lng
      }
      coverImgUrl
      offersDelivery
      offersPickup
    }
    menuBook {
      id
    }
    itemLists {
      id
      name
      items {
        id
        name
        description
        displayPrice
        imageUrl
        quickAddContext {
          isEligible
          price {
            unitAmount
          }
          nestedOptions
        }
      }
    }
  }
}
"#;

pub const ITEM_PAGE: &str = r#"
query itemPage(
  $storeId: ID!
  $itemId: ID!
  $isMerchantPreview: Boolean
  $isNested: Boolean!
  $fulfillmentType: FulfillmentType
) {
  itemPage(
    storeId: $storeId
    itemId: $itemId
    isMerchantPreview: $isMerchantPreview
    fulfillmentType: $fulfillmentType
  ) {
    itemHeader @skip(if: $isNested) {
      name
      description
      unitAmount
      imgUrl
      caloricInfoDisplayString
      quantityLimit
      dietaryTagsList {
        type
        abbreviatedTagDisplayString
        fullTagDisplayString
      }
    }
    optionLists {
      name
      isOptional
      minNumOptions
      maxNumOptions
      options {
        id
        name
        unitAmount
        displayString
        nestedExtrasList {
          name
          isOptional
          minNumOptions
          maxNumOptions
          options {
            id
            name
            unitAmount
            displayString
          }
        }
      }
    }
  }
}
"#;

pub const CONVENIENCE_SEARCH_QUERY: &str = r#"
query convenienceSearchQuery($input: RetailSearchInput!) {
  retailSearch(input: $input) {
    legoRetailItems {
      id
      custom
    }
  }
}
"#;

pub const LIST_CARTS: &str = r#"
query listCarts($input: ListCartsInput!) {
  listCarts(input: $input) {
    id
    subtotal
    groupCart
    restaurant {
      id
      name
      business {
        name
      }
    }
    orders {
      orderItems {
        id
        quantity
        singlePrice
        nestedOptions
        specialInstructions
        item {
          id
          name
        }
      }
    }
  }
}
"#;

pub const ADD_CART_ITEM: &str = r#"
mutation addCartItem(
  $addCartItemInput: AddCartItemInput!
  $fulfillmentContext: FulfillmentContextInput!
  $cartContext: CartContextInput
  $returnCartFromOrderService: Boolean
  $monitoringContext: MonitoringContextInput
  $lowPriorityBatchAddCartItemInput: [AddCartItemInput!]
  $shouldKeepOnlyOneActiveCart: Boolean
) {
  addCartItemV2(
    addCartItemInput: $addCartItemInput
    fulfillmentContext: $fulfillmentContext
    cartContext: $cartContext
    returnCartFromOrderService: $returnCartFromOrderService
    monitoringContext: $monitoringContext
    lowPriorityBatchAddCartItemInput: $lowPriorityBatchAddCartItemInput
    shouldKeepOnlyOneActiveCart: $shouldKeepOnlyOneActiveCart
  ) {
    id
    subtotal
    orders {
      orderItems {
        id
        quantity
        item {
          id
          name
        }
      }
    }
  }
}
"#;

pub const REMOVE_CART_ITEM_V2: &str = r#"
mutation removeCartItemV2($cartId: ID!, $itemId: ID!) {
  removeCartItemV2(cartId: $cartId, itemId: $itemId) {
    id
  }
}
"#;

pub const DELETE_CART: &str = r#"
mutation deleteCart($cartId: ID!) {
  deleteCart(cartId: $cartId)
}
"#;

pub const TOTAL_FEE_TALLY: &str = r#"
query totalFeeTally(
  $consumerId: ID!
  $cartId: ID
  $storeId: ID
  $submarketId: ID
  $currency: String
  $isCardPayment: Boolean
) {
  totalFeeTally(
    consumerId: $consumerId
    cartId: $cartId
    storeId: $storeId
    submarketId: $submarketId
    currency: $currency
    isCardPayment: $isCardPayment
  ) {
    summary
    lineItemGroups {
      groupId
      groupLabel
      isGroupLabelVisible
      lineItems {
        label
        finalMoney {
          unitAmount
          displayString
        }
        originalMoney {
          unitAmount
          displayString
        }
      }
    }
    styledSummary {
      displayString
    }
    totalBeforeTaxes {
      unitAmount
      currency
      displayString
    }
  }
}
"#;

pub const CREATE_ORDER_FROM_CART: &str = r#"
mutation createOrderFromCart(
  $cartId: ID!
  $total: Int!
  $sosDeliveryFee: Int!
  $isPickupOrder: Boolean!
  $verifiedAgeRequirement: Boolean!
  $deliveryTime: String!
  $menuOptions: [String]
  $stripeToken: String
  $attributionData: String
  $fulfillsOwnDeliveries: Boolean
  $budgetId: String
  $teamId: String
  $giftOptions: GiftOptionsInput
  $recipientShippingDetails: RecipientShippingDetails
  $storeId: String
  $tipAmounts: [TipAmount!]
  $paymentMethod: Int
  $deliveryOptionType: DeliveryOptionType
  $workOrderOptions: WorkOrderOptionsInput
  $isCardPayment: Boolean
  $programId: String
  $membershipId: String
) {
  createOrderFromCart(
    cartId: $cartId
    total: $total
    sosDeliveryFee: $sosDeliveryFee
    isPickupOrder: $isPickupOrder
    verifiedAgeRequirement: $verifiedAgeRequirement
    deliveryTime: $deliveryTime
    menuOptions: $menuOptions
    stripeToken: $stripeToken
    attributionData: $attributionData
    fulfillsOwnDeliveries: $fulfillsOwnDeliveries
    budgetId: $budgetId
    teamId: $teamId
    giftOptions: $giftOptions
    recipientShippingDetails: $recipientShippingDetails
    storeId: $storeId
    tipAmounts: $tipAmounts
    paymentMethod: $paymentMethod
    deliveryOptionType: $deliveryOptionType
    workOrderOptions: $workOrderOptions
    isCardPayment: $isCardPayment
    programId: $programId
    membershipId: $membershipId
  ) {
    cartId
    orderUuid
    isFirstOrderCart
    isFirstNewVerticalsOrderCart
  }
}
"#;

pub const POLL_ORDER_PAYMENT_STATUS: &str = r#"
query pollOrderPaymentStatus($orderId: ID!) {
  pollOrderPaymentStatus(orderId: $orderId) {
    paid
    paymentStatus
    errorType
    errorMessage
  }
}
"#;

pub const GET_CONSUMER_ORDERS_WITH_DETAILS: &str = r#"
query getConsumerOrdersWithDetails {
  getConsumerOrdersWithDetails {
    orderDetails {
      orderUuid
      storeId
      storeName
      grandTotal {
        unitAmount
        displayString
      }
      totalCharged {
        unitAmount
        displayString
      }
      createdAt
      submittedAt
      deliveryStatus
      orderStatus
      orderItems {
        id
        name
        quantity
      }
    }
  }
}
"#;

pub const GET_AVAILABLE_ADDRESSES: &str = r#"
query getAvailableAddresses {
  getAvailableAddresses {
    id
    street
    city
    state
    zipCode
    lat
    lng
  }
}
"#;

pub const UPDATE_CONSUMER_DEFAULT_ADDRESS: &str = r#"
mutation updateConsumerDefaultAddress($defaultAddressId: ID!) {
  updateConsumerDefaultAddress(defaultAddressId: $defaultAddressId) {
    __typename
  }
}
"#;

pub const GET_PAYMENT_METHOD_LIST: &str = r#"
query getPaymentMethodList {
  getPaymentMethodList {
    id
    last4
    expMonth
    expYear
    isDefault
    type
    card {
      brand
      last4
      expMonth
      expYear
    }
  }
}
"#;
